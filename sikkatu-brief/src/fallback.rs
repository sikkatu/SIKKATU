// SPDX-License-Identifier: AGPL-3.0-or-later
//! `parse_fallback`: the statements of a simple brief without a language model, with the
//! vocabulary of `data/brief_words.json` and `data/room_names.json` (after HarnessBIM
//! `agents/brief.py` 360-436, `parse_fallback` and `_parse_*`, which keeps the agent
//! working with no key at all). It reads plain turns only: storeys, the plot as
//! `20 x 30 m`, the side of the entry, setbacks, the area of the house, rooms with their
//! number, area and storey, rooms next to each other, the roof, a few wishes and the
//! budget. Every statement quotes the words it was read from, exactly as they stand in
//! the text. What it does not read is left to the model or the agent, never guessed.

use sikkatu_model::Lang;
use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use sikkatu_model::{
    AdjacencyRule, FootprintShape, Paving, RoofWishKind, RoomKind, Side, ThingKind, YardWish,
};

use crate::data::{fold, room_of_word};
use crate::facts::{
    BriefFacts, BudgetSaid, Currency, Feature, FootprintSaid, LinkSaid, Plot, Quote, RoofPart,
    RoofSaid, RoomSaid, Said,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Words {
    #[allow(dead_code)]
    note: String,
    numbers: std::collections::BTreeMap<String, f64>,
    half_levels: Vec<String>,
    house_words: Vec<String>,
    road_words: Vec<String>,
    area_units_other: Vec<Unit>,
    land_units: Vec<Unit>,
    range_words: Vec<(String, String)>,
    filler: Vec<String>,
    levels: Vec<(String, u8)>,
    level_nouns: Vec<String>,
    floors: Vec<(String, u8)>,
    /// The words of a storey that stand after its noun (the Spanish "planta baja").
    floors_after: Vec<String>,
    floor_alone: Vec<String>,
    sides: Vec<(String, Side)>,
    entry_words: Vec<String>,
    plot_words: Vec<String>,
    by_words: Vec<String>,
    metres: Vec<String>,
    millimetres: Vec<String>,
    centimetres: Vec<String>,
    area_units: Vec<String>,
    area_unit_stems: Vec<String>,
    total_words: Vec<String>,
    setback_words: Vec<String>,
    roof_words: Vec<String>,
    /// The shape of the house by a stem or by two words; the pieces of Thai phrases the cut
    /// of a run needs; the yard of an L, where it looks, and "away" before a road (PR 5.7).
    shapes: Vec<(String, FootprintShape)>,
    shape_parts: Vec<String>,
    yard_words: Vec<String>,
    yards: Vec<(String, YardWish)>,
    away_words: Vec<String>,
    /// The kinds of roof by a stem, or by two words (the Spanish "of two waters").
    roofs: Vec<(String, RoofWishKind)>,
    /// The slope of a roof and its degrees (PR 5.7).
    slope_words: Vec<String>,
    degree_words: Vec<String>,
    /// The eaves and how long they are; the edges of a roof and a gentler slope there; how
    /// high it may be (PR 5.7).
    eaves_words: Vec<String>,
    short_words: Vec<String>,
    long_words: Vec<String>,
    edge_words: Vec<String>,
    gentle_words: Vec<String>,
    no_higher: Vec<String>,
    /// What the terraces on the wings of a U are paved with, phrases of `phrase_at` (PR 5.7).
    pavings: Vec<(String, Paving)>,
    features: Vec<(String, Feature)>,
    links: Vec<(String, AdjacencyRule)>,
    budget_words: Vec<String>,
    currencies: Vec<(String, Currency)>,
    millions: Vec<String>,
    thousands: Vec<String>,
    ten_thousands: Vec<String>,
    confirm_no: ConfirmNo,
    refuse: Refuse,
    kind_names: BTreeMap<String, Vec<String>>,
    bedroom_words: Vec<String>,
    room_phrases: Vec<RoomPhrase>,
    /// How many people will live in the house (PR 8.2): phrases of `phrase_at` with `#`
    /// where the number stands; after one with a point at its end the part is over.
    occupants: Vec<String>,
    /// The heavy things of a client, and the words that put one into a room (PR 4.8).
    things: Vec<ThingPhrase>,
    place_words: Vec<String>,
    contrast: Contrast,
    same_names: Vec<SameName>,
    living_words: Vec<String>,
    whole_words: Vec<String>,
    /// Words of Chinese or Thai that stay whole when a run is cut into words (a side of
    /// two, the height of a storey), PR 3.17.
    compound_words: Vec<String>,
    floor_number: Vec<String>,
    after_rooms: Vec<String>,
    classifiers: Vec<String>,
    joins: Vec<String>,
    /// Words that name a room only right after a number: the Thai "3 bedrooms" of a
    /// listing, the English "3 bed 2 bath".
    count_rooms: Vec<(String, RoomKind)>,
    /// The width and the depth of a plot said in words (PR 3.17).
    width_words: Cues,
    depth_words: Cues,
    /// Words that may stand between a word of width or depth and its number ("ancho de").
    cue_links: Vec<String>,
}

/// The words of one side of a plot: before its number ("width 20 m") or after it ("20 m
/// wide").
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cues {
    before: Vec<String>,
    after: Vec<String>,
}

/// A unit of area other than the square metre: its words (all whole but the last, which
/// is a stem) and how many m² one of it is.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unit {
    words: Vec<String>,
    m2: f64,
}

/// A room of two words or more (the Russian "living rooms", PR 3.12): a phrase of
/// `phrase_at`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomPhrase {
    words: String,
    kind: RoomKind,
}

/// The words of a heavy thing (PR 4.8): a phrase of `phrase_at`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThingPhrase {
    words: String,
    kind: ThingKind,
}

/// Words that set two rooms apart (PR 3.12): "the other room" and "one of the rooms".
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contrast {
    other: Vec<String>,
    one_of: Vec<String>,
}

/// One name in the languages of a brief (PR 3.12).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SameName {
    ru: String,
    en: String,
    #[serde(rename = "zh-CN")]
    zh_cn: String,
    th: String,
    #[serde(rename = "es-MX")]
    es_mx: String,
}

impl SameName {
    fn get(&self, l: Lang) -> &str {
        match l {
            Lang::Ru => &self.ru,
            Lang::En => &self.en,
            Lang::ZhCn => &self.zh_cn,
            Lang::Th => &self.th,
            Lang::EsMx => &self.es_mx,
        }
    }
}

/// The words of a refusal of a room or a wish (PR 3.12): before it or after it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Refuse {
    before: Vec<String>,
    after: Vec<String>,
}

/// The words of an explicit "no" to the summary of a brief (PR 3.12).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmNo {
    first: Vec<String>,
    any: Vec<String>,
    except: Vec<String>,
}

/// Whether `name` names the whole kind `k` rather than a room of it ("living rooms" said of
/// bedrooms, "bathrooms"), in any form: such a name is no name, and the rooms get the
/// name of their kind, numbered (PR 3.12).
pub fn names_its_kind(k: RoomKind, name: &str) -> bool {
    let n = fold(name.trim());
    words()
        .kind_names
        .get(&crate::data::kind_key(k))
        .is_some_and(|list| list.iter().any(|w| fold(w) == n))
}

/// Whether `quote` has a word of the whole ("the whole wall", "entirely"): a share of
/// one stands on it as on "100 %" (PR 3.15).
pub fn says_whole(quote: &str) -> bool {
    let ws = words();
    fold(quote)
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| ws.whole_words.iter().any(|x| fold(x) == w))
}

/// `name` in the language of the brief when it is one of `same_names` in another
/// (the Russian name of a master bedroom in an English brief is "Master bedroom"), else
/// `name` (PR 3.12; five languages, PR 3.17).
pub fn name_in(name: &str, lang: Lang) -> String {
    let n = fold(name.trim());
    words()
        .same_names
        .iter()
        .find(|s| Lang::ALL.iter().any(|&l| fold(s.get(l)) == n))
        .map_or_else(|| name.to_string(), |s| s.get(lang).to_string())
}

/// Whether the words `quote` name bedrooms and not the living room: "3 living rooms"
/// in the Russian sense, which a model may read as living rooms (PR 3.12).
pub fn says_bedrooms(quote: &str) -> bool {
    let ws = words();
    let q = fold(quote);
    ws.bedroom_words.iter().any(|w| q.contains(&fold(w)))
        && !ws.living_words.iter().any(|w| q.contains(&fold(w)))
}

/// Whether the words `a` and `b` set their rooms apart: one says "the other room" and the
/// other "one of the rooms" ("the bathroom upstairs of one of the rooms has a window" and
/// "the other room upstairs, where the bathroom is plain"), so the two are not one pair
/// of a bedroom and its bathroom (PR 3.12).
pub fn contrast(a: &str, b: &str) -> bool {
    let ws = words();
    let has = |q: &str, list: &[String]| {
        let q = fold(q);
        let t: Vec<&str> = q
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        list.iter().any(|p| {
            let p = fold(p);
            let words: Vec<&str> = p.split_whitespace().collect();
            (0..t.len()).any(|i| {
                words.iter().enumerate().all(|(k, w)| {
                    t.get(i + k).is_some_and(|x| match w.strip_suffix('*') {
                        Some(stem) => x.starts_with(stem),
                        None => x == w,
                    })
                })
            })
        })
    };
    let (other, one) = (&ws.contrast.other, &ws.contrast.one_of);
    (has(a, other) && has(b, one)) || (has(b, other) && has(a, one))
}

/// Whether `reply` says nothing but yes or no ("Yes, now it is all right", "No, not
/// so"): every word of it a word of agreement or courtesy (`filler`) or a word of a plain
/// "no" (`confirm_no`). Such a reply to a summary names no fact of the house, so the
/// dialogue does not read it into the brief (PR 3.12): a "no" written as a note, or a
/// "yes" read again, would change the summary the user is saying yes to.
pub fn only_yes_or_no(reply: &str) -> bool {
    let ws = words();
    let text = fold(reply.trim());
    let flat: Vec<&str> = text
        .split(|ch: char| !(ch.is_alphanumeric() || ch == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    let no: Vec<String> = ws
        .confirm_no
        .first
        .iter()
        .chain(&ws.confirm_no.any)
        .flat_map(|p| {
            fold(p)
                .split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    !flat.is_empty()
        && flat
            .iter()
            .all(|w| ws.filler.iter().any(|f| fold(f) == *w) || no.iter().any(|n| n == w))
}

/// The words that make `reply` an explicit "no" to the summary of a brief: its first word
/// a word of "no", or a turn of "not so" anywhere in it, unless it says "no objections"
/// (`confirm_no` of `data/brief_words.json`). A reply in a script without spaces between
/// words (Chinese, Thai) is read by its beginning.
pub fn reply_says_no(reply: &str) -> Option<String> {
    let c = &words().confirm_no;
    let text = fold(reply.trim());
    // Words joined by single spaces, the punctuation between them dropped.
    let flat: String = text
        .split(|ch: char| !(ch.is_alphanumeric() || ch == '\''))
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let padded = format!(" {flat} ");
    let has = |phrase: &String| {
        let p = fold(phrase);
        if p.chars().any(char::is_whitespace)
            || p.chars()
                .all(|ch| ch.is_ascii() || ('\u{0400}'..='\u{04ff}').contains(&ch))
        {
            padded.contains(&format!(" {p} "))
        } else {
            flat.contains(&p)
        }
    };
    if c.except.iter().any(has) {
        return None;
    }
    let first = flat.split(' ').next().unwrap_or("");
    let by_first = c.first.iter().find(|w| {
        let w = fold(w);
        let spaced = w
            .chars()
            .all(|ch| ch.is_ascii() || ('\u{0400}'..='\u{04ff}').contains(&ch));
        if spaced {
            first == w
        } else {
            flat.starts_with(&w)
        }
    });
    by_first
        .or_else(|| c.any.iter().find(|p| has(p)))
        .map(|w| w.to_string())
}

fn words() -> &'static Words {
    static W: OnceLock<Words> = OnceLock::new();
    W.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/brief_words.json"))
            .expect("data/brief_words.json fits its type")
    })
}

fn starts(list: &[String], w: &str) -> bool {
    list.iter().any(|s| w.starts_with(s.as_str()))
}

fn exact(list: &[String], w: &str) -> bool {
    list.iter().any(|s| s == w)
}

fn stem_value<T: Copy>(list: &[(String, T)], w: &str) -> Option<T> {
    list.iter()
        .filter(|(s, _)| w.starts_with(s.as_str()))
        .max_by_key(|(s, _)| s.chars().count())
        .map(|(_, v)| *v)
}

/// One word of the text: where it stands, folded, and in which sentence and part of a
/// sentence (between commas) it is.
#[derive(Clone, Debug)]
struct Tok {
    start: usize,
    end: usize,
    w: String,
    sentence: usize,
    part: usize,
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '-' || c == '\'' || c == '²' || is_mark(c)
}

/// Whether `w` is a noun of a storey: a stem of `level_nouns`, the whole word in Chinese
/// and Thai (the Chinese "storey height" starts with "storey", PR 3.17).
fn level_noun(w: &str) -> bool {
    let ws = words();
    if w.chars().any(crate::data::unspaced) {
        exact(&ws.level_nouns, w)
    } else {
        starts(&ws.level_nouns, w)
    }
}

/// A letter of the Thai script.
fn thai(c: char) -> bool {
    ('\u{0e00}'..='\u{0e7f}').contains(&c)
}

/// A vowel or tone sign written over or under a letter (Thai), part of its letter.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{0e31}' | '\u{0e34}'..='\u{0e3a}' | '\u{0e47}'..='\u{0e4e}')
}

/// A Chinese numeral (PR 3.17).
fn han_digit(c: char) -> Option<u32> {
    "\u{96f6}\u{4e00}\u{4e8c}\u{4e09}\u{56db}\u{4e94}\u{516d}\u{4e03}\u{516b}\u{4e5d}"
        .chars()
        .position(|d| d == c)
        .map(|p| p as u32)
        .or((c == '\u{4e24}').then_some(2))
        .or((c == '\u{3007}').then_some(0))
}

pub(crate) fn han_numeral(c: char) -> bool {
    han_digit(c).is_some() || matches!(c, '\u{5341}' | '\u{767e}' | '\u{5343}')
}

/// A number in Chinese numerals: "\u{4e09}" 3, "\u{5341}\u{4e8c}" 12, "\u{4e00}\u{767e}\u{4e94}\u{5341}" 150.
pub(crate) fn han_number(w: &str) -> Option<f64> {
    if w.is_empty() || !w.chars().all(han_numeral) {
        return None;
    }
    let (mut total, mut digit) = (0u32, None::<u32>);
    for c in w.chars() {
        let unit = match c {
            '\u{5341}' => 10,
            '\u{767e}' => 100,
            '\u{5343}' => 1000,
            _ => {
                digit = han_digit(c);
                continue;
            }
        };
        total += digit.take().unwrap_or(1) * unit;
    }
    Some(f64::from(total + digit.unwrap_or(0)))
}

/// The words of the vocabulary written in Chinese or Thai, longest first: what a run of
/// such letters is cut into.
fn lexicon() -> &'static [String] {
    static L: OnceLock<Vec<String>> = OnceLock::new();
    L.get_or_init(|| {
        let ws = words();
        let mut all: Vec<String> = ws.numbers.keys().cloned().collect();
        for list in [
            &ws.half_levels,
            &ws.house_words,
            &ws.road_words,
            &ws.filler,
            &ws.level_nouns,
            &ws.floor_alone,
            &ws.entry_words,
            &ws.plot_words,
            &ws.by_words,
            &ws.metres,
            &ws.millimetres,
            &ws.centimetres,
            &ws.area_units,
            &ws.area_unit_stems,
            &ws.total_words,
            &ws.setback_words,
            &ws.roof_words,
            &ws.shape_parts,
            &ws.yard_words,
            &ws.away_words,
            &ws.slope_words,
            &ws.degree_words,
            &ws.eaves_words,
            &ws.short_words,
            &ws.long_words,
            &ws.edge_words,
            &ws.gentle_words,
            &ws.no_higher,
            &ws.budget_words,
            &ws.millions,
            &ws.thousands,
            &ws.ten_thousands,
            &ws.whole_words,
            &ws.compound_words,
            &ws.living_words,
            &ws.bedroom_words,
            &ws.refuse.before,
            &ws.refuse.after,
            &ws.confirm_no.first,
            &ws.confirm_no.any,
            &ws.confirm_no.except,
        ] {
            all.extend(list.iter().cloned());
        }
        all.extend(ws.levels.iter().map(|x| x.0.clone()));
        all.extend(ws.floors.iter().map(|x| x.0.clone()));
        all.extend(ws.sides.iter().map(|x| x.0.clone()));
        all.extend(ws.roofs.iter().map(|x| x.0.clone()));
        all.extend(ws.shapes.iter().map(|x| x.0.clone()));
        all.extend(ws.yards.iter().map(|x| x.0.clone()));
        all.extend(ws.pavings.iter().map(|x| x.0.clone()));
        all.extend(ws.features.iter().map(|x| x.0.clone()));
        all.extend(ws.links.iter().map(|x| x.0.clone()));
        all.extend(ws.currencies.iter().map(|x| x.0.clone()));
        all.extend(ws.kind_names.values().flatten().cloned());
        all.extend(ws.land_units.iter().flat_map(|u| u.words.iter().cloned()));
        all.extend(
            ws.area_units_other
                .iter()
                .flat_map(|u| u.words.iter().cloned()),
        );
        all.extend(crate::data::names().stems.iter().map(|x| x.0.clone()));
        // The other lists of words, that the cut of a run needs as well (PR 3.17).
        all.extend(
            ws.range_words
                .iter()
                .flat_map(|(a, b)| [a.clone(), b.clone()]),
        );
        for list in [
            &ws.contrast.other,
            &ws.contrast.one_of,
            &ws.floors_after,
            &ws.floor_number,
            &ws.after_rooms,
            &ws.classifiers,
            &ws.joins,
            &ws.width_words.before,
            &ws.width_words.after,
            &ws.depth_words.before,
            &ws.depth_words.after,
            &ws.cue_links,
        ] {
            all.extend(list.iter().cloned());
        }
        all.extend(ws.count_rooms.iter().map(|x| x.0.clone()));
        all.extend(
            ws.same_names
                .iter()
                .flat_map(|n| Lang::ALL.map(|l| n.get(l).to_string())),
        );
        all.extend(
            ws.room_phrases
                .iter()
                .flat_map(|p| p.words.split_whitespace().map(str::to_string)),
        );
        all.extend(
            ws.occupants
                .iter()
                .flat_map(|p| p.split([' ', '#', '.']).map(str::to_string)),
        );
        all.extend(ws.things.iter().map(|p| p.words.clone()));
        all.extend(ws.place_words.iter().cloned());
        all.extend(
            crate::program::house_program()
                .named
                .iter()
                .flat_map(|n| n.stems.iter().cloned()),
        );
        let mut all: Vec<String> = all
            .into_iter()
            .map(|w| fold(&w))
            .filter(|w| !w.contains(' ') && w.chars().any(crate::data::unspaced))
            .collect();
        all.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
        all.dedup();
        all
    })
}

/// The words of `raw`, as byte ranges: the whole of it when it has no Chinese or Thai
/// letter; else its runs of other letters and digits, its Chinese numbers, the longest
/// words of the vocabulary and single letters with their signs between (PR 3.17).
fn segment(raw: &str) -> Vec<(usize, usize)> {
    if !raw.chars().any(crate::data::unspaced) {
        return vec![(0, raw.len())];
    }
    let low = fold(raw);
    // Folding keeps these scripts and the digits byte for byte; a word of other letters
    // whose case folds to another length is kept whole.
    if low.len() != raw.len() {
        return vec![(0, raw.len())];
    }
    let chars: Vec<(usize, char)> = raw.char_indices().collect();
    let end_of = |k: usize| chars.get(k).map_or(raw.len(), |x| x.0);
    let mut out = Vec::new();
    let mut k = 0;
    while k < chars.len() {
        let (at, c) = chars[k];
        if !crate::data::unspaced(c) {
            let mut m = k;
            while m < chars.len() && !crate::data::unspaced(chars[m].1) {
                m += 1;
            }
            out.push((at, end_of(m)));
            k = m;
            continue;
        }
        if let Some(word) = lexicon().iter().find(|w| low[at..].starts_with(w.as_str())) {
            let stop = at + word.len();
            out.push((at, stop));
            while k < chars.len() && chars[k].0 < stop {
                k += 1;
            }
            continue;
        }
        if han_numeral(c) {
            let mut m = k;
            while m < chars.len() && han_numeral(chars[m].1) {
                m += 1;
            }
            out.push((at, end_of(m)));
            k = m;
            continue;
        }
        let mut m = k + 1;
        while m < chars.len() && is_mark(chars[m].1) {
            m += 1;
        }
        out.push((at, end_of(m)));
        k = m;
    }
    out
}

fn tokens(text: &str) -> Vec<Tok> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let (mut sentence, mut part) = (0, 0);
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        if word_char(c) {
            let mut j = i;
            loop {
                let (_, cj) = chars[j];
                let next = chars.get(j + 1).map(|x| x.1);
                let after = chars.get(j + 2).map(|x| x.1);
                // A decimal comma or point between digits stays inside the number.
                if cj.is_ascii_digit()
                    && matches!(next, Some(',') | Some('.'))
                    && after.is_some_and(|a| a.is_ascii_digit())
                {
                    j += 2;
                    continue;
                }
                // A Thai abbreviation keeps its point ("\u{e15}\u{e23}.\u{e21}", square
                // metres, PR 3.17).
                if thai(cj) && next == Some('.') && after.is_some_and(thai) {
                    j += 2;
                    continue;
                }
                if next.is_some_and(word_char) {
                    j += 1;
                    continue;
                }
                break;
            }
            let end = chars.get(j + 1).map_or(text.len(), |x| x.0);
            let raw = &text[at..end];
            let raw = raw.trim_matches(|c| c == '-' || c == '\'');
            if !raw.is_empty() {
                let start = at + text[at..].find(raw).unwrap_or(0);
                // Chinese and Thai put no spaces between words: such a run is cut into
                // the words of the vocabulary (PR 3.17).
                for (a, b) in segment(raw) {
                    out.push(Tok {
                        start: start + a,
                        end: start + b,
                        w: fold(&raw[a..b]),
                        sentence,
                        part,
                    });
                }
            }
            i = j + 1;
            continue;
        }
        match c {
            '.' | '!' | '?' | ';' | '\n' | '\u{3002}' | '\u{ff01}' | '\u{ff1f}' | '\u{ff1b}' => {
                sentence += 1;
                part = 0;
            }
            '\u{ff0c}' | '\u{3001}' | '\u{ff1a}' | '\u{ff08}' | '\u{ff09}' => part += 1,
            // A dash between two numbers ("120\u{2013}150") is a range, not a pause.
            '\u{2014}' | '\u{2013}' if between_digits(text, at, c) => {}
            ',' | ':' | '(' | ')' | '\u{2014}' | '\u{2013}' => part += 1,
            '\u{00d7}' | '$' => out.push(Tok {
                start: at,
                end: at + c.len_utf8(),
                w: c.to_string(),
                sentence,
                part,
            }),
            _ => {}
        }
        i += 1;
    }
    out
}

/// Whether the dash `c` at `at` stands between two digits, spaces aside.
fn between_digits(text: &str, at: usize, c: char) -> bool {
    let before = text[..at].trim_end().chars().last();
    let after = text[at + c.len_utf8()..].trim_start().chars().next();
    before.is_some_and(|b| b.is_ascii_digit()) && after.is_some_and(|a| a.is_ascii_digit())
}

/// The middle of a range written as one word ("120-150").
fn range_in_word(w: &str) -> Option<f64> {
    let (a, b) = w.split_once('-')?;
    Some((number(a)? + number(b)?) / 2.0)
}

/// A side of the world named alone: "south", "southern", not "south-east" (a side of two
/// is no side of the entry, PR 3.12).
fn side_of(w: &str) -> Option<Side> {
    let ws = words();
    let (stem, side) = ws
        .sides
        .iter()
        .filter(|(s, _)| w.starts_with(s.as_str()))
        .max_by_key(|(s, _)| s.chars().count())?;
    let rest = &w[stem.len()..];
    let two = ws
        .sides
        .iter()
        .any(|(s, v)| v != side && rest.contains(s.as_str()));
    (!two).then_some(*side)
}

/// Whether `w` names two sides of the world ("south-east").
fn two_sides(w: &str) -> bool {
    let ws = words();
    ws.sides.iter().any(|(s, _)| w.starts_with(s.as_str())) && side_of(w).is_none()
}

/// A number in words of the vocabulary ("three", "one and a half"), any case.
pub fn number_word(w: &str) -> Option<f64> {
    words().numbers.get(&fold(w)).copied()
}

/// A number written in digits (`2,5` and `2.5` alike; Thai and full-width digits too) or
/// in words (Chinese numerals, PR 3.17).
fn number(w: &str) -> Option<f64> {
    let ascii: String = w
        .chars()
        .map(|c| match c {
            '\u{0e50}'..='\u{0e59}' => char::from(b'0' + (c as u32 - 0x0e50) as u8),
            '\u{ff10}'..='\u{ff19}' => char::from(b'0' + (c as u32 - 0xff10) as u8),
            _ => c,
        })
        .collect();
    let w = ascii.as_str();
    if let Some(v) = han_number(w) {
        return Some(v);
    }
    if w.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        let t = w.replace(',', ".");
        if t.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return t.parse().ok();
        }
        return None;
    }
    words().numbers.get(w).copied()
}

/// Whether the number at `j` is a width (`true`) or a depth of a plot by the words beside
/// it, and the index of the last word of that: a word of its side right before it (or
/// before a word of `cue_links`), else one after it, past its unit and a link (PR 3.17).
fn side_cue(r: &Reader, j: usize) -> Option<(bool, usize)> {
    let ws = words();
    let is = |list: &[String], w: &str| {
        list.iter().any(|c| {
            if c.chars().any(crate::data::unspaced) {
                w == c
            } else {
                w.starts_with(c.as_str())
            }
        })
    };
    let side = |w: &str, before: bool| {
        let (a, b) = if before {
            (&ws.width_words.before, &ws.depth_words.before)
        } else {
            (&ws.width_words.after, &ws.depth_words.after)
        };
        if is(a, w) {
            Some(true)
        } else if is(b, w) {
            Some(false)
        } else {
            None
        }
    };
    let n = r.t.len();
    let unit = j + 1 < n && r.same_sentence(j, j + 1) && metres_per(r.w(j + 1)).is_some();
    let end = if unit { j + 1 } else { j };
    let mut k = j;
    if k > 0 && r.same_sentence(k - 1, j) && exact(&ws.cue_links, r.w(k - 1)) {
        k -= 1;
    }
    if k > 0 && r.same_sentence(k - 1, j) {
        if let Some(wide) = side(r.w(k - 1), true) {
            return Some((wide, end));
        }
    }
    let mut a = end + 1;
    if a < n && r.same_sentence(j, a) && exact(&ws.cue_links, r.w(a)) {
        a += 1;
    }
    (a < n && r.same_sentence(j, a))
        .then(|| side(r.w(a), false))
        .flatten()
        .map(|wide| (wide, a))
}

/// A number written with separators of thousands, without them: `5,000,000`, `1,234.5`,
/// `5.000.000`; `5,000` too unless the comma is decimal. `None` for any other word.
fn without_thousands(w: &str, comma_decimal: bool) -> Option<String> {
    let (int, frac) = match w.split_once('.') {
        Some((a, b)) if a.contains(',') && b.chars().all(|c| c.is_ascii_digit()) => (a, Some(b)),
        _ => (w, None),
    };
    for sep in [',', '.'] {
        let groups: Vec<&str> = int.split(sep).collect();
        let fits = groups.len() >= 2
            && (1..=3).contains(&groups[0].len())
            && groups
                .iter()
                .all(|g| !g.is_empty() && g.chars().all(|c| c.is_ascii_digit()))
            && groups[1..].iter().all(|g| g.len() == 3);
        if !fits || (sep == '.' && (groups.len() < 3 || frac.is_some())) {
            continue;
        }
        if sep == ',' && groups.len() == 2 && frac.is_none() && comma_decimal {
            return None;
        }
        let mut out = groups.concat();
        if let Some(f) = frac {
            out.push('.');
            out.push_str(f);
        }
        return Some(out);
    }
    None
}

/// How many metres one unit of length is: `m` 1, `mm` 0.001, `cm` 0.01 (PR 3.10).
fn metres_per(unit: &str) -> Option<f64> {
    let ws = words();
    if exact(&ws.metres, unit) {
        Some(1.0)
    } else if exact(&ws.millimetres, unit) {
        Some(0.001)
    } else if exact(&ws.centimetres, unit) {
        Some(0.01)
    } else {
        None
    }
}

/// `20x30`, `18x32m`, `20000x30000mm` (also with the Cyrillic letter ha) written as one
/// word: the two numbers in metres.
fn by_in_word(w: &str) -> Option<(f64, f64)> {
    let sep = w.find(['x', '\u{0445}', '\u{00d7}'])?;
    let (a, rest) = w.split_at(sep);
    let rest = &rest[rest.chars().next()?.len_utf8()..];
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    let unit = &rest[digits.len()..];
    let k = if unit.is_empty() {
        1.0
    } else {
        metres_per(unit)?
    };
    Some((number(a)? * k, number(&digits)? * k))
}

fn is_area_unit(w: &str) -> bool {
    let ws = words();
    exact(&ws.area_units, w) || starts(&ws.area_unit_stems, w)
}

/// A whole number from 1 to 10.
fn count(w: &str) -> Option<u8> {
    let n = number(w)?;
    (n.fract() == 0.0 && (1.0..=10.0).contains(&n)).then_some(n as u8)
}

struct Reader<'a> {
    text: &'a str,
    t: Vec<Tok>,
    used: Vec<bool>,
}

impl Reader<'_> {
    fn quote(&self, a: usize, b: usize) -> String {
        self.text[self.t[a].start..self.t[b].end].to_string()
    }

    fn same_sentence(&self, a: usize, b: usize) -> bool {
        self.t[a].sentence == self.t[b].sentence
    }

    fn same_part(&self, a: usize, b: usize) -> bool {
        self.same_sentence(a, b) && self.t[a].part == self.t[b].part
    }

    fn w(&self, i: usize) -> &str {
        &self.t[i].w
    }

    fn mark(&mut self, a: usize, b: usize) {
        for u in &mut self.used[a..=b] {
            *u = true;
        }
    }

    /// The first token after `i` (at most `reach` on, same sentence) that `f` accepts.
    fn ahead(&self, i: usize, reach: usize, f: impl Fn(&str) -> bool) -> Option<usize> {
        (i + 1..self.t.len().min(i + 1 + reach))
            .take_while(|&j| self.same_sentence(i, j))
            .find(|&j| f(self.w(j)))
    }

    /// The number at `j` when it is in degrees, by the sign or the word after it or in one
    /// word with it ("30-degree"), and the index of its last word.
    fn degrees(&self, j: usize) -> Option<(f64, usize)> {
        let ws = words();
        if self.used[j] {
            return None;
        }
        if let Some((v, w)) = self.w(j).split_once('-') {
            let deg = number(v).filter(|_| starts(&ws.degree_words, w))?;
            return Some((deg, j));
        }
        let deg = number(self.w(j))?;
        if self.text[self.t[j].end..]
            .trim_start()
            .starts_with('\u{b0}')
        {
            return Some((deg, j));
        }
        let word = j + 1 < self.t.len()
            && self.same_part(j, j + 1)
            && starts(&ws.degree_words, self.w(j + 1));
        word.then_some((deg, j + 1))
    }

    /// One of `units` right after `j`: how many m² one is and the index of its last word.
    fn unit_at(&self, j: usize, units: &[Unit]) -> Option<(f64, usize)> {
        units.iter().find_map(|u| {
            let last = j + u.words.len();
            if last >= self.t.len() || !self.same_sentence(j, last) {
                return None;
            }
            let fits = u.words.iter().enumerate().all(|(k, w)| {
                let x = self.w(j + 1 + k);
                if k + 1 == u.words.len() {
                    x.starts_with(w.as_str())
                } else {
                    x == w
                }
            });
            fits.then_some((u.m2, last))
        })
    }

    /// The number at `j`, or the middle of a range ending at `j` ("120-150", "120 \u{2013}
    /// 150", "from 120 to 150", PR 3.12).
    fn value_at(&self, j: usize) -> Option<f64> {
        let w = self.w(j);
        if let Some(m) = range_in_word(w) {
            return Some(m);
        }
        let v = number(w)?;
        if j >= 1 && self.same_sentence(j - 1, j) {
            let gap = self.text[self.t[j - 1].end..self.t[j].start].trim();
            if let (Some(a), true) = (
                number(self.w(j - 1)),
                matches!(gap, "-" | "\u{2013}" | "\u{2014}"),
            ) {
                return Some((a + v) / 2.0);
            }
        }
        if j >= 3 && self.same_sentence(j - 3, j) {
            let pair = (self.w(j - 3), self.w(j - 1));
            let range = words()
                .range_words
                .iter()
                .any(|(a, b)| pair == (a.as_str(), b.as_str()));
            if let (true, Some(a)) = (range, number(self.w(j - 2))) {
                return Some((a + v) / 2.0);
            }
        }
        Some(v)
    }

    /// A number at `j` followed by a unit of area of a house or a room: the area in m² and
    /// the index of the unit's last word. Square feet are taken in m² (PR 3.12).
    fn area_at(&self, j: usize) -> Option<(f64, usize)> {
        let v = self.value_at(j)?;
        if let Some((k, u)) = self.unit_at(j, &words().area_units_other) {
            return Some((v * k, u));
        }
        let u = j + 1;
        (u < self.t.len() && self.same_sentence(j, u) && is_area_unit(self.w(u))).then_some((v, u))
    }
}

/// The statements of `text` that the vocabulary reads.
pub fn parse_fallback(text: &str) -> BriefFacts {
    parse_fallback_for(text, &[])
}

/// The kinds of the rooms a brief has.
pub fn kinds_of(p: &sikkatu_model::Project) -> Vec<RoomKind> {
    p.brief.program.iter().map(|r| r.kind).collect()
}

/// [`parse_fallback`] of words said to a brief that has rooms of the kinds `known`: a room
/// that is only the place of a heavy thing ("a tank in the bathroom upstairs") is the one
/// the brief has, and a new one when it has none (PR 4.8).
pub fn parse_fallback_for(text: &str, known: &[RoomKind]) -> BriefFacts {
    let ws = words();
    let mut t = tokens(text);
    // Numbers written with commas of thousands are one number ("5,000,000"); one group
    // after a comma ("5,000") is a thousand except in Russian, whose comma is decimal
    // (PR 3.17).
    let comma_decimal = Lang::of(text) == Lang::Ru;
    for x in &mut t {
        if let Some(w) = without_thousands(&x.w, comma_decimal) {
            x.w = w;
        }
    }
    let n = t.len();
    let mut r = Reader {
        text,
        used: vec![false; n],
        t,
    };
    let mut f = BriefFacts::default();

    for i in 0..n {
        let w = r.w(i).to_string();
        // A storey and a half: two storeys, the upper one under the roof, and a note of
        // the words (PR 3.12).
        let half_word = starts(&ws.half_levels, &w);
        let half_number = number(&w) == Some(1.5)
            && i + 1 < n
            && r.same_sentence(i, i + 1)
            && level_noun(r.w(i + 1))
            && !is_floor_noun(r.w(i + 1));
        if half_word || half_number {
            let last = if half_word { i } else { i + 1 };
            let quote = r.quote(i, last);
            f.levels_count.push(Said::new(2, &quote));
            f.notes.push(Said::new(quote.clone(), &quote));
            r.mark(i, last);
            continue;
        }
        // Storeys: a word of its own, or a number and "storeys" (not "on the 2nd floor").
        if let Some(v) = stem_value(&ws.levels, &w) {
            f.levels_count.push(Said::new(v, &r.quote(i, i)));
            r.mark(i, i);
            continue;
        }
        if let Some((a, b)) = w.split_once('-') {
            if let (Some(c), true) = (count(a), level_noun(b)) {
                if (1..=3).contains(&c) {
                    f.levels_count.push(Said::new(c, &r.quote(i, i)));
                    r.mark(i, i);
                    continue;
                }
            }
        }
        if let Some(c) = count(&w) {
            let j = i + 1;
            if j < n
                && r.same_sentence(i, j)
                && level_noun(r.w(j))
                && !is_floor_noun(r.w(j))
                && (1..=3).contains(&c)
            {
                f.levels_count.push(Said::new(c, &r.quote(i, j)));
                r.mark(i, j);
            }
        }
    }

    // The entry: "entry ... from the south"; the road the same way. The road is the side
    // of the entry to the plot: an entry from another side is the door of the house, a
    // note. A side of two ("south-east") is no side of the entry: a note (PR 3.12).
    let mut entries: Vec<(Side, String, bool)> = Vec::new();
    for i in 0..n {
        let road = starts(&ws.road_words, r.w(i));
        if r.used[i] || !(road || starts(&ws.entry_words, r.w(i))) {
            continue;
        }
        let Some(j) = r.ahead(i, 5, |x| side_of(x).is_some() || two_sides(x)) else {
            continue;
        };
        let quote = r.quote(i, j);
        r.mark(i, j);
        match side_of(r.w(j)) {
            Some(side) => entries.push((side, quote, road)),
            None => f.notes.push(Said::new(quote.clone(), &quote)),
        }
    }
    let road: Vec<Side> = entries.iter().filter(|e| e.2).map(|e| e.0).collect();
    for (side, quote, is_road) in entries {
        if is_road || road.is_empty() || road.contains(&side) {
            f.entry_side.push(Said::new(side, &quote));
        } else {
            f.notes.push(Said::new(quote.clone(), &quote));
        }
    }

    // The plot: "plot 20 by 30 m" or "plot 20x30".
    for i in 0..n {
        if r.used[i] || !starts(&ws.plot_words, r.w(i)) {
            continue;
        }
        let mut found = None;
        for j in i + 1..n.min(i + 7) {
            if !r.same_sentence(i, j) {
                break;
            }
            if let Some((a, b)) = by_in_word(r.w(j)) {
                found = Some((a, b, j));
                break;
            }
            let k = j + 1;
            let m = j + 2;
            if m < n
                && r.same_sentence(j, m)
                && number(r.w(j)).is_some()
                && exact(&ws.by_words, r.w(k))
                && number(r.w(m)).is_some()
            {
                let a = number(r.w(j)).expect("checked");
                let b = number(r.w(m)).expect("checked");
                found = Some((a, b, m));
                break;
            }
        }
        if let Some((a, b, mut last)) = found {
            let mut k = 1.0;
            if last + 1 < n && r.same_sentence(last, last + 1) {
                if let Some(m) = metres_per(r.w(last + 1)) {
                    k = m;
                    last += 1;
                }
            }
            let plot = Plot {
                width_m: a * k,
                depth_m: b * k,
            };
            f.plot.push(Said::new(plot, &r.quote(i, last)));
            r.mark(i, last);
        }
    }

    // The plot in words: its width and its depth, each a number with a word of its side
    // before it ("width 20 m", the Thai "wide 20 metres") or after it ("20 m wide", the
    // Spanish "10 m de frente"), after a word of the plot in the same sentence (PR 3.17).
    for i in 0..n {
        if r.used[i] || !f.plot.is_empty() || !starts(&ws.plot_words, r.w(i)) {
            continue;
        }
        let (mut width, mut depth, mut last) = (None, None, i);
        for j in i + 1..n.min(i + 16) {
            if !r.same_sentence(i, j) {
                break;
            }
            let Some(v) = number(r.w(j)).filter(|_| !r.used[j]) else {
                continue;
            };
            let Some((wide, end)) = side_cue(&r, j) else {
                continue;
            };
            let k = (j + 1 < n && r.same_sentence(j, j + 1))
                .then(|| metres_per(r.w(j + 1)))
                .flatten()
                .unwrap_or(1.0);
            let slot = if wide { &mut width } else { &mut depth };
            if slot.is_none() {
                *slot = Some(v * k);
                last = last.max(end);
            }
            if width.is_some() && depth.is_some() {
                break;
            }
        }
        if let (Some(width_m), Some(depth_m)) = (width, depth) {
            f.plot
                .push(Said::new(Plot { width_m, depth_m }, &r.quote(i, last)));
            r.mark(i, last);
        }
    }

    // The area of a plot in sotkas, acres or hectares: a note, the plot needs its sides
    // (PR 3.12).
    for i in 0..n {
        if r.used[i] || !starts(&ws.plot_words, r.w(i)) {
            continue;
        }
        let land = (i + 1..n.min(i + 5))
            .take_while(|&j| r.same_sentence(i, j))
            .find_map(|j| {
                number(r.w(j))?;
                r.unit_at(j, &ws.land_units).map(|(_, u)| u)
            });
        if let Some(u) = land {
            let quote = r.quote(i, u);
            f.notes.push(Said::new(quote.clone(), &quote));
            r.mark(i, u);
        }
    }

    // The sides of the house: "a house 10 by 12 m" is its footprint (PR 3.12).
    for i in 0..n {
        if r.used[i] || !exact(&ws.house_words, r.w(i)) {
            continue;
        }
        let mut found = None;
        for j in i + 1..n.min(i + 5) {
            if !r.same_sentence(i, j) || r.used[j] {
                break;
            }
            if let Some((a, b)) = by_in_word(r.w(j)) {
                found = Some((a, b, j));
                break;
            }
            let (k, m) = (j + 1, j + 2);
            if m < n
                && r.same_sentence(j, m)
                && number(r.w(j)).is_some()
                && exact(&ws.by_words, r.w(k))
                && number(r.w(m)).is_some()
                && r.area_at(m).is_none()
            {
                let a = number(r.w(j)).expect("checked");
                let b = number(r.w(m)).expect("checked");
                found = Some((a, b, m));
                break;
            }
        }
        if let Some((a, b, mut last)) = found {
            let mut k = 1.0;
            if last + 1 < n && r.same_sentence(last, last + 1) {
                if let Some(m) = metres_per(r.w(last + 1)) {
                    k = m;
                    last += 1;
                }
            }
            let (a, b) = (a * k, b * k);
            let fp = FootprintSaid {
                max_area_m2: Some(a * b),
                max_side_m: Some(a.max(b)),
                shape: Some(FootprintShape::Rect),
                yard: None,
            };
            f.footprint.push(Said::new(fp, &r.quote(i, last)));
            r.mark(i, last);
        }
    }

    shape_of_house(&mut r, &mut f.footprint);

    // Setbacks: "setback ... 3 m".
    for i in 0..n {
        if r.used[i] || !starts(&ws.setback_words, r.w(i)) {
            continue;
        }
        if let Some(j) = r.ahead(i, 6, |x| number(x).is_some()) {
            let u = j + 1;
            if let Some(k) = (u < n && r.same_sentence(j, u))
                .then(|| metres_per(r.w(u)))
                .flatten()
            {
                let v = number(r.w(j)).expect("found") * k;
                f.setback_m.push(Said::new(v, &r.quote(i, u)));
                r.mark(i, u);
            }
        }
    }

    paving_of_terraces(&mut r, &mut f.roof);

    // The roof: a kind of roof next to the word "roof", and its slope (PR 5.7).
    for i in 0..n {
        let Some((kind, last)) = kind_of_roof(&r, i) else {
            continue;
        };
        let near = (i.saturating_sub(2)..n.min(last + 3))
            .filter(|&j| (j < i || j > last) && r.same_sentence(i, j))
            .find(|&j| starts(&ws.roof_words, r.w(j)));
        if let Some(j) = near {
            let (a, b) = (i.min(j), last.max(j));
            let slope = slope_of_roof(&r, a, b);
            let (a, b) = slope.map_or((a, b), |s| (s.1, s.2));
            let mut roof = RoofSaid::of(kind);
            roof.slope_deg = slope.map(|s| s.0);
            f.roof.push(Said::new(roof, &r.quote(a, b)));
            r.mark(a, b);
        }
    }
    more_of_roof(&mut r, &mut f.roof);

    // The budget: "budget ... 3 million baht".
    for i in 0..n {
        if !starts(&ws.budget_words, r.w(i)) {
            continue;
        }
        let Some(j) = r.ahead(i, 5, |x| number(x).is_some()) else {
            continue;
        };
        let mut total = number(r.w(j)).expect("found");
        let mut last = j;
        if j + 1 < n && r.same_sentence(j, j + 1) {
            if starts(&ws.millions, r.w(j + 1)) {
                total *= 1_000_000.0;
                last = j + 1;
            } else if starts(&ws.thousands, r.w(j + 1)) {
                total *= 1_000.0;
                last = j + 1;
            } else if exact(&ws.ten_thousands, r.w(j + 1)) {
                total *= 10_000.0;
                last = j + 1;
            }
        }
        // The currency after the sum, or its sign before it ("$1,250,000", PR 3.17).
        let cur = (last + 1..n.min(last + 3))
            .take_while(|&k| r.same_sentence(last, k))
            .find_map(|k| stem_value(&ws.currencies, r.w(k)).map(|c| (c, k, k)))
            .or_else(|| {
                (j > i + 1)
                    .then(|| stem_value(&ws.currencies, r.w(j - 1)))
                    .flatten()
                    .map(|c| (c, j - 1, last))
            });
        if let Some((mut currency, at, k)) = cur {
            // A dollar sign in Mexico is a peso.
            if currency == Currency::Usd && r.w(at) == "$" && Lang::of(text) == Lang::EsMx {
                currency = Currency::Mxn;
            }
            f.budget
                .push(Said::new(BudgetSaid { total, currency }, &r.quote(i, k)));
            r.mark(i, k);
        }
    }

    refusals(&mut r, &mut f);
    occupants(&mut r, &mut f);
    rooms(&mut r, &mut f, known);

    // The area of the house: an area left over after the rooms, with a word of the
    // house before it in the sentence. The first noun of the sentence says whose area it
    // is: a room ("the kitchen of the house ... of at least 20 m2") takes it when its
    // group has none (PR 3.12).
    for i in 0..n {
        if r.used[i] {
            continue;
        }
        let Some((v, u)) = r.area_at(i) else {
            continue;
        };
        let start = (0..i)
            .rev()
            .take_while(|&k| r.same_sentence(k, i))
            .last()
            .unwrap_or(i);
        let first = (start..i).find_map(|k| match room_of_word(r.w(k)) {
            Some((kind, _)) => Some(Some(kind)),
            None => house_noun(r.w(k)).then_some(None),
        });
        if let Some(Some(kind)) = first {
            if let Some(g) = f
                .rooms
                .iter_mut()
                .rev()
                .find(|g| g.kind == kind && g.area_m2.is_none())
            {
                g.area_m2 = Some(v);
                r.mark(i, u);
                continue;
            }
        }
        let from = (0..i)
            .rev()
            .take_while(|&k| r.same_sentence(k, i))
            .find(|&k| starts(&ws.total_words, r.w(k)));
        if let Some(k) = from {
            f.total_area_m2.push(Said::new(v, &r.quote(k, u)));
            r.mark(k.max(i), u);
        }
    }

    // Rooms next to each other: "kitchen next to the living room".
    for i in 0..n {
        let Some(rel) = stem_value(&ws.links, r.w(i)) else {
            continue;
        };
        let a = (0..i)
            .rev()
            .take_while(|&k| r.same_part(k, i))
            .find_map(|k| room_of_word(r.w(k)).map(|(kind, _)| (kind, k)));
        let b = (i + 1..n.min(i + 4))
            .take_while(|&k| r.same_part(i, k))
            .find_map(|k| room_of_word(r.w(k)).map(|(kind, _)| (kind, k)));
        if let (Some((ka, ia)), Some((kb, ib))) = (a, b) {
            if ka != kb {
                f.links.push(LinkSaid {
                    a: ka,
                    b: kb,
                    rel,
                    a_floor: None,
                    b_floor: None,
                    source: Quote::new(&r.quote(ia, ib)),
                });
            }
        }
    }

    // Wishes that are not rooms.
    for i in 0..n {
        if r.used[i] {
            continue;
        }
        if let Some(feature) = stem_value(&ws.features, r.w(i)) {
            if !f.features.iter().any(|s| s.value == feature) {
                f.features.push(Said::new(feature, &r.quote(i, i)));
            }
        }
    }
    f
}

/// The parts of `text` (between stops, commas, dashes and the words "and", "or", "but")
/// that no quote of `f` stands on, each in its words; parts of only greetings and words of
/// wanting are no parts (PR 3.12). Quotes are found as `find_quote` finds them.
/// `brief.parse` names them (`unread`) for any reader. The fallback does not make notes of
/// them: it cannot tell a wish from words of the dialogue ("we take the second one"), and
/// a note changes the brief.
pub fn unread(text: &str, f: &BriefFacts) -> Vec<String> {
    let ws = words();
    let mut spans: Vec<std::ops::Range<usize>> = Vec::new();
    let mut quotes = Vec::new();
    if let Ok(v) = serde_json::to_value(f) {
        collect_quotes(&v, &mut quotes);
    }
    for q in &quotes {
        if let Some(m) = sikkatu_llm::quote_in(text, q) {
            spans.push(m.span);
        }
    }
    let toks = tokens(text);
    // The words of the phrases of storeys, and whether a room took a storey.
    let placed = f.rooms.iter().any(|g| g.floor.is_some());
    let storey: Vec<std::ops::Range<usize>> = {
        let r = Reader {
            text,
            used: vec![false; toks.len()],
            t: toks.clone(),
        };
        let (_, in_phrase) = storeys_of_words(&r);
        toks.iter()
            .zip(in_phrase)
            .filter(|(_, p)| *p)
            .map(|(t, _)| t.start..t.end)
            .collect()
    };
    let storey_part = |a: usize, b: usize| {
        let mut inside = toks
            .iter()
            .filter(|t| a <= t.start && t.end <= b)
            .peekable();
        inside.peek().is_some() && inside.all(|t| storey.contains(&(t.start..t.end)))
    };
    let joins = [
        "\u{0438}",
        "\u{0430}",
        "\u{043d}\u{043e}",
        "\u{0438}\u{043b}\u{0438}",
        "and",
        "or",
        "but",
        "y",
        "o",
        "pero",
    ];
    // Parts: runs of words within one part of a sentence, cut at joining words. Thai
    // writes a space where other languages write a comma or a point: a space between two
    // Thai letters cuts a part too (PR 3.17).
    let mut parts: Vec<(usize, usize)> = Vec::new();
    let mut cur: Option<(usize, usize, usize, usize)> = None;
    for t in &toks {
        let cut = joins.contains(&t.w.as_str());
        let thai_space = cur.is_some_and(|(_, end, _, _)| {
            let gap = &text[end..t.start];
            gap.chars().any(char::is_whitespace)
                && text[..end].chars().last().is_some_and(thai)
                && text[t.start..].chars().next().is_some_and(thai)
        });
        match cur {
            Some((a, _, s, p)) if !cut && !thai_space && t.sentence == s && t.part == p => {
                cur = Some((a, t.end, s, p));
            }
            _ => {
                if let Some((a, b, _, _)) = cur.take() {
                    parts.push((a, b));
                }
                if !cut {
                    cur = Some((t.start, t.end, t.sentence, t.part));
                }
            }
        }
    }
    if let Some((a, b, _, _)) = cur {
        parts.push((a, b));
    }
    parts
        .into_iter()
        .filter(|&(a, b)| !spans.iter().any(|s| s.start < b && a < s.end))
        // Heavy things have a list of their own ([`heavy_things`], PR 4.8).
        .filter(|&(a, b)| heavy_things(&text[a..b]).is_empty())
        // A storey said before its rooms in a part of its own ("Floor 1: the living
        // room") is read when a room took a storey (PR 3.17).
        .filter(|&(a, b)| !(placed && storey_part(a, b)))
        .map(|(a, b)| text[a..b].trim().to_string())
        .filter(|p| {
            let word = |w: &str| !exact(&ws.filler, w) && !exact(&ws.house_words, w);
            if !p.chars().any(crate::data::unspaced) {
                return fold(p)
                    .split(|c: char| !c.is_alphanumeric())
                    .filter(|w| !w.is_empty())
                    .any(|w| w.chars().count() > 2 && word(w));
            }
            // In Chinese and Thai a word of two letters is a word (PR 3.17).
            tokens(p).iter().any(|t| {
                let n = t.w.chars().filter(|c| !is_mark(*c)).count();
                let unspaced = t.w.chars().any(crate::data::unspaced);
                (n > 2 || (unspaced && n >= 2)) && word(&t.w)
            })
        })
        .collect()
}

/// A statement the fallback read in a reply and the model left out (PR 3.12): the field of
/// the facts and the words of the user.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Missed {
    pub field: String,
    pub quote: String,
}

/// The values of a block of the project without where they were said.
fn bare(v: &serde_json::Value) -> serde_json::Value {
    match v {
        serde_json::Value::Object(o) => serde_json::Value::Object(
            o.iter()
                .filter(|(k, _)| k.as_str() != "source")
                .map(|(k, x)| (k.clone(), bare(x)))
                .collect(),
        ),
        serde_json::Value::Array(a) => serde_json::Value::Array(a.iter().map(bare).collect()),
        other => other.clone(),
    }
}

/// Whether field `name` (`brief.levels_count`, `site.boundary`) of `a` and `b` holds other
/// values, wherever they were said.
fn differs(a: &sikkatu_model::Project, b: &sikkatu_model::Project, name: &str) -> bool {
    let Some((block, key)) = name.split_once('.') else {
        return false;
    };
    let of = |p: &sikkatu_model::Project| {
        let v = match block {
            "site" => serde_json::to_value(&p.site),
            _ => serde_json::to_value(&p.brief),
        };
        v.map(|v| bare(&v[key])).unwrap_or_default()
    };
    of(a) != of(b)
}

/// What the fallback reads in `text` that the model's reading of it left out (PR 3.12):
/// a field whose value the fallback's statements would change in the brief `before` and
/// the model's (the brief `after`) did not, and a kind of room the fallback would add that
/// `after` has none of. Values are compared without where they were said. The model's
/// reading is applied; this only says what to ask about.
pub fn missed_by_model(
    before: &sikkatu_model::Project,
    after: &sikkatu_model::Project,
    text: &str,
    op: u64,
) -> Vec<Missed> {
    let mut fb = parse_fallback_for(text, &kinds_of(after));
    crate::limits::take_within_limits(&mut fb);
    let mut probe = before.clone();
    let lang = sikkatu_model::lang::current();
    if crate::apply::apply(&mut probe, &fb, op, lang).is_err() {
        return Vec::new();
    }
    let quote = |v: Option<&Quote>| v.map(|q| q.quote.clone()).unwrap_or_default();
    let fields: [(&str, &str, Option<&Quote>); 11] = [
        (
            "levels_count",
            "brief.levels_count",
            fb.levels_count.first().map(|s| &s.source),
        ),
        (
            "entry_side",
            "brief.entry_side",
            fb.entry_side.first().map(|s| &s.source),
        ),
        ("plot", "site.boundary", fb.plot.first().map(|s| &s.source)),
        (
            "setback_m",
            "site.setbacks",
            fb.setback_m.first().map(|s| &s.source),
        ),
        (
            "total_area_m2",
            "brief.total_area_m2",
            fb.total_area_m2.first().map(|s| &s.source),
        ),
        (
            "footprint",
            "brief.footprint",
            fb.footprint.first().map(|s| &s.source),
        ),
        ("roof", "brief.roof", fb.roof.first().map(|s| &s.source)),
        (
            "features",
            "brief.features",
            fb.features.first().map(|s| &s.source),
        ),
        (
            "budget",
            "brief.budget",
            fb.budget.first().map(|s| &s.source),
        ),
        (
            "storey_height_m",
            "brief.storey_height_mm",
            fb.storey_height_m.first().map(|s| &s.source),
        ),
        (
            "occupants",
            "brief.occupants",
            fb.occupants.first().map(|s| &s.source),
        ),
    ];
    let mut out = Vec::new();
    for (field, changed, q) in fields {
        if q.is_some() && differs(before, &probe, changed) && !differs(before, after, changed) {
            out.push(Missed {
                field: field.to_string(),
                quote: quote(q),
            });
        }
    }
    for g in &fb.rooms {
        let in_probe = probe.brief.program.iter().any(|r| r.kind == g.kind);
        let in_after = after.brief.program.iter().any(|r| r.kind == g.kind);
        let refused = after.brief.refused_rooms.iter().any(|r| r.value == g.kind);
        let key = serde_json::to_value(g.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        let field = format!("rooms.{key}");
        if in_probe && !in_after && !refused && !out.iter().any(|m| m.field == field) {
            out.push(Missed {
                field,
                quote: g.source.quote.clone(),
            });
        }
    }
    out
}

/// Every quote in a statement of the facts, as written.
fn collect_quotes(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(o) => {
            if let Some(q) = o.get("quote").and_then(|q| q.as_str()) {
                out.push(q.to_string());
            }
            o.values().for_each(|x| collect_quotes(x, out));
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| collect_quotes(x, out)),
        _ => {}
    }
}

/// The Russian noun of storey in the locative case ("on the floor"): the storey a room is
/// on, not a number of storeys.
fn is_floor_noun(w: &str) -> bool {
    w == "\u{044d}\u{0442}\u{0430}\u{0436}\u{0435}"
}

/// The shape of the house and where the yard of an L looks (PR 5.7), each a statement of its
/// own: "an L-shaped house", "the yard to the sun", "the yard away from the road". A shape
/// named closer to the plot than to the house is that of the plot.
fn shape_of_house(r: &mut Reader, out: &mut Vec<Said<FootprintSaid>>) {
    let ws = words();
    let n = r.t.len();
    let mut found: Vec<(FootprintSaid, usize, usize)> = Vec::new();
    let of = |shape, yard| FootprintSaid {
        max_area_m2: None,
        max_side_m: None,
        shape,
        yard,
    };
    // How far the nearest word of `list` in the sentence of `i` is.
    let near = |r: &Reader, i: usize, list: &[String]| {
        let same = (0..n).filter(|&j| r.same_sentence(i, j) && starts(list, r.w(j)));
        same.map(|j| i.abs_diff(j)).min()
    };
    let mut i = 0;
    while i < n {
        let pair = (i + 1 < n && r.same_part(i, i + 1)).then(|| (r.w(i), r.w(i + 1)));
        let two = |s: &str| s.split_once(' ').is_some_and(|q| Some(q) == pair);
        let hit = match ws.shapes.iter().find(|(s, _)| two(s)) {
            Some((_, v)) => Some((*v, i + 1)),
            None => stem_value(&ws.shapes, r.w(i)).map(|v| (v, i)),
        };
        if let Some((shape, last)) = hit.filter(|_| !r.used[i]) {
            let house = near(r, i, &ws.house_words);
            let plot = near(r, i, &ws.plot_words);
            if plot.is_none_or(|p| house.is_some_and(|h| h <= p)) {
                found.push((of(Some(shape), None), i, last));
                i = last;
            }
        }
        i += 1;
    }
    // A short word is compared whole: the Spanish sun begins many others.
    let look = |w: &str| {
        let fits = |s: &str| w == s || s.chars().count() > 4 && w.starts_with(s);
        ws.yards.iter().find(|(s, _)| fits(s)).map(|(_, v)| *v)
    };
    for y in 0..n {
        if !starts(&ws.yard_words, r.w(y)) || r.used[y] {
            continue;
        }
        let same: Vec<usize> = (0..n).filter(|&j| r.same_part(y, j)).collect();
        let sun = same.iter().find_map(|&j| Some((look(r.w(j))?, j)));
        let away = || {
            let road = |&&j: &&usize| starts(&ws.road_words, r.w(j));
            let j = *same.iter().find(road)?;
            let from = (j.saturating_sub(3)..j).any(|k| exact(&ws.away_words, r.w(k)));
            from.then_some((YardWish::Away, j))
        };
        if let Some((wish, j)) = sun.or_else(away) {
            found.push((of(None, Some(wish)), y.min(j), y.max(j)));
        }
    }
    for (said, a, b) in found {
        out.push(Said::new(said, &r.quote(a, b)));
        r.mark(a, b);
    }
}

/// The kind of roof named at `i`, by one word or by two, and the last of them.
fn kind_of_roof(r: &Reader, i: usize) -> Option<(RoofWishKind, usize)> {
    let ws = words();
    let pair = (i + 1 < r.t.len() && r.same_part(i, i + 1)).then(|| (r.w(i), r.w(i + 1)));
    let two = |s: &str| s.split_once(' ').is_some_and(|q| Some(q) == pair);
    match ws.roofs.iter().find(|(s, _)| two(s)) {
        Some((_, kind)) => Some((*kind, i + 1)),
        None => stem_value(&ws.roofs, r.w(i)).map(|kind| (kind, i)),
    }
}

/// The slope of the roof whose words are `a` to `b`, in degrees, and the first and the last
/// word of both: the degrees after it, close by or with a word of slope before them, but not
/// those of a plot; else the degrees right before it ("a 30-degree gable roof").
fn slope_of_roof(r: &Reader, a: usize, b: usize) -> Option<(f64, usize, usize)> {
    let ws = words();
    let after = (b + 1..r.t.len().min(b + 8))
        .take_while(|&j| r.same_sentence(b, j))
        .find_map(|j| r.degrees(j).map(|(deg, last)| (deg, j, last)));
    if let Some((deg, j, last)) = after {
        let between = |list: &[String]| (b + 1..j).any(|k| starts(list, r.w(k)));
        let close = j - b <= 3 && r.same_part(b, j);
        if (close || between(&ws.slope_words)) && !between(&ws.plot_words) {
            return Some((deg, a, last));
        }
    }
    (a.saturating_sub(2)..a).find_map(|j| {
        let (deg, last) = r.degrees(j)?;
        (last + 1 == a && r.same_part(j, a)).then_some((deg, j, b))
    })
}

/// The paving of the terraces on the wings of a U, "tiles on adjustable supports" (PR 5.7).
fn paving_of_terraces(r: &mut Reader, out: &mut Vec<Said<RoofSaid>>) {
    let n = r.t.len();
    let mut i = 0;
    while i < n {
        let of = |(p, v): &(String, Paving)| Some((phrase_at(r, i, i, p)?, *v));
        let hit = words().pavings.iter().filter_map(of).max_by_key(|x| x.0);
        if let Some((last, v)) = hit.filter(|h| (i..=h.0).all(|k| !r.used[k])) {
            let said = RoofSaid::of(RoofWishKind::Any).and(RoofPart::of_paving(v), None);
            out.push(Said::new(said, &r.quote(i, last)));
            r.mark(i, last);
            i = last;
        }
        i += 1;
    }
}

/// What else the words say of the roof (PR 5.7), each a statement of its own: a slope without
/// a kind, how high it may be, the eaves, another slope at the edges.
fn more_of_roof(r: &mut Reader, out: &mut Vec<Said<RoofSaid>>) {
    let ws = words();
    let n = r.t.len();
    let any = || RoofSaid::of(RoofWishKind::Any);
    // A length at `j`, metres, and its last word.
    let length = |r: &Reader, j: usize| {
        let v = number(r.w(j)).filter(|_| j + 1 < n && r.same_sentence(j, j + 1))?;
        Some((v * metres_per(r.w(j + 1))?, j + 1))
    };
    fn add(r: &mut Reader, out: &mut Vec<Said<RoofSaid>>, roof: RoofSaid, a: usize, b: usize) {
        out.push(Said::new(roof, &r.quote(a, b)));
        r.mark(a, b);
    }
    // The sentences that speak of a roof.
    let tells =
        |r: &Reader, i: usize| starts(&ws.roof_words, r.w(i)) || starts(&ws.eaves_words, r.w(i));
    let of_roof: std::collections::BTreeSet<usize> = (0..n)
        .filter(|&i| tells(r, i))
        .map(|i| r.t[i].sentence)
        .collect();
    for i in 0..n {
        if !starts(&ws.roof_words, r.w(i)) {
            continue;
        }
        let limit = (i + 1..n.min(i + 8))
            .take_while(|&j| r.same_sentence(i, j))
            .find_map(|j| {
                let last = ws.no_higher.iter().find_map(|p| phrase_at(r, j, j, p))?;
                let (m, last) = (last + 1 < n).then(|| length(r, last + 1)).flatten()?;
                Some((m, j, last))
            });
        if let Some((m, first, last)) = limit {
            let roof = any().and(RoofPart::TopM, Some(m));
            // The words between the roof and its height may say more of it.
            out.push(Said::new(roof, &r.quote(i, last)));
            r.mark(first, last);
        }
        if !r.used[i] {
            if let Some((deg, a, b)) = slope_of_roof(r, i, i) {
                let edge = (a..=b).any(|j| starts(&ws.edge_words, r.w(j)));
                if !edge {
                    let mut roof = any();
                    roof.slope_deg = Some(deg);
                    add(r, out, roof, a, b);
                }
            }
        }
    }
    for i in 0..n {
        if r.used[i] || !starts(&ws.eaves_words, r.w(i)) {
            continue;
        }
        // "The eaves shorter, 50 cm", but not "short eaves, no higher than 8 m".
        let of_eaves = |j: usize| {
            let other = starts(&ws.edge_words, r.w(j)) || starts(&ws.roof_words, r.w(j));
            let limit = ws.no_higher.iter().any(|p| phrase_at(r, j, j, p).is_some());
            r.same_sentence(i, j) && !r.used[j] && !other && !limit
        };
        let after = (i + 1..n.min(i + 6))
            .take_while(|&j| of_eaves(j))
            .find_map(|j| length(r, j).map(|(m, last)| (m, i, last)));
        let before = (i.saturating_sub(3)..i)
            .filter(|&j| r.same_sentence(j, i))
            .find_map(|j| {
                length(r, j)
                    .filter(|x| x.1 + 1 == i)
                    .map(|(m, _)| (m, j, i))
            });
        if let Some((m, a, b)) = after.or(before) {
            add(r, out, any().and(RoofPart::OverhangM, Some(m)), a, b);
            continue;
        }
        let near = (i.saturating_sub(2)..n.min(i + 4)).filter(|&j| r.same_sentence(i, j));
        let word = near.into_iter().find_map(|j| {
            let short = starts(&ws.short_words, r.w(j)).then_some(RoofPart::ShortEaves);
            let long = || starts(&ws.long_words, r.w(j)).then_some(RoofPart::LongEaves);
            short.or_else(long).map(|e| (e, j))
        });
        if let Some((e, j)) = word {
            add(r, out, any().and(e, None), i.min(j), i.max(j));
        }
    }
    for i in 0..n {
        let s = r.t[i].sentence;
        let near = of_roof.contains(&s) || s > 0 && of_roof.contains(&(s - 1));
        if r.used[i] || !near || !starts(&ws.edge_words, r.w(i)) {
            continue;
        }
        let mut roof = any();
        let (mut first, mut last) = (i, i);
        let after = (i + 1..n.min(i + 8))
            .take_while(|&j| r.same_sentence(i, j))
            .find_map(|j| r.degrees(j).map(|(deg, to)| (deg, i, to)));
        // "20 degrees at the edges".
        let before = (i.saturating_sub(4)..i)
            .filter(|&j| r.same_part(j, i))
            .find_map(|j| r.degrees(j).map(|(deg, _)| (deg, j, i)));
        if let Some((deg, from, to)) = before.or(after) {
            roof = roof.and(RoofPart::EdgeSlopeDeg, Some(deg));
            (first, last) = (from, to);
        }
        let around = (i.saturating_sub(4)..n.min(i + 6)).filter(|&j| r.same_sentence(i, j));
        let gentle: Vec<usize> = around
            .filter(|&j| starts(&ws.gentle_words, r.w(j)))
            .collect();
        if roof.more.is_empty() && gentle.is_empty() {
            continue;
        }
        if !gentle.is_empty() {
            roof = roof.and(RoofPart::GentleEdges, None);
        }
        let wide = (i + 1..n.min(i + 12))
            .take_while(|&j| r.same_sentence(i, j) && !starts(&ws.eaves_words, r.w(j)))
            .find_map(|j| length(r, j).filter(|_| !r.used[j]));
        if let Some((m, to)) = wide {
            roof = roof.and(RoofPart::EdgeM, Some(m));
            last = last.max(to);
        }
        let first = gentle.iter().copied().fold(first, usize::min);
        let last = gentle.iter().copied().fold(last, usize::max);
        add(r, out, roof, first, last);
    }
}

/// The storey a phrase at `i` names: an ordinal and a storey noun, an ordinal after
/// "on", a number and the storey noun of place, or a word of its own ("upstairs").
fn floor_at(r: &Reader, i: usize) -> Option<(u8, usize)> {
    let ws = words();
    let w = r.w(i);
    let next = (i + 1 < r.t.len() && r.same_sentence(i, i + 1)).then(|| r.w(i + 1));
    if exact(&ws.floor_alone, w) {
        return stem_value(&ws.floors, w).map(|v| (v, i));
    }
    if let Some(v) = stem_value(&ws.floors, w) {
        if next.is_some_and(level_noun) {
            return Some((v, i + 1));
        }
        let prev = (i > 0 && r.same_sentence(i - 1, i)).then(|| r.w(i - 1));
        if prev.is_some_and(|p| p == "\u{043d}\u{0430}" || p == "on" || p == "the") {
            return Some((v, i));
        }
    }
    if let (Some(c), Some(x)) = (count(w), next) {
        if is_floor_noun(x) && (1..=3).contains(&c) {
            return Some((c, i + 1));
        }
    }
    // A storey noun and then its number or its word: "floor 2", the Thai "storey 1", the
    // Spanish "planta baja" (PR 3.17). A noun after a storey word or a number belongs to
    // them ("on the second floor three bedrooms", "2 floors"): the number after it counts
    // rooms.
    let prev = (i > 0 && r.same_sentence(i - 1, i)).then(|| r.w(i - 1));
    let owned = prev.is_some_and(|p| stem_value(&ws.floors, p).is_some() || count(p).is_some());
    if let Some(x) = next.filter(|_| level_noun(w) && !owned) {
        // Only the nouns of `floor_number` take a number ("floor 2", not the Russian
        // "storeys: 2").
        let numbered = exact(&ws.floor_number, w);
        if let Some(c) = count(x).filter(|c| numbered && (1..=3).contains(c)) {
            return Some((c, i + 1));
        }
        if let Some(v) = stem_value(&ws.floors, x).filter(|_| exact(&ws.floors_after, x)) {
            return Some((v, i + 1));
        }
    }
    None
}

/// Whether `w` is a word of the house in any of its forms (the Russian genitive of
/// "house", "houses"): a word of `house_words` and at most three letters more (not the
/// Russian adjective "of the home").
fn house_noun(w: &str) -> bool {
    words()
        .house_words
        .iter()
        .any(|h| w.starts_with(h.as_str()) && w.chars().count() <= h.chars().count() + 3)
}

/// Whether the words from `start` in the part of word `at` are the phrase `phrase`: its
/// words exact, a word with a star a stem.
fn phrase_at(r: &Reader, start: usize, at: usize, phrase: &str) -> Option<usize> {
    let mut k = start;
    for p in phrase.split_whitespace() {
        if k >= r.t.len() || !r.same_part(k, at) {
            return None;
        }
        let p = fold(p);
        let ok = match p.strip_suffix('*') {
            Some(stem) => r.w(k).starts_with(stem),
            None => r.w(k) == p,
        };
        if !ok {
            return None;
        }
        k += 1;
    }
    Some(k - 1)
}

/// A heavy thing whose words begin at word `i`, and their last word: the longest phrase.
fn thing_at(r: &Reader, i: usize) -> Option<(ThingKind, usize)> {
    let all = words().things.iter();
    let found = all.filter_map(|p| Some((p.kind, phrase_at(r, i, i, &p.words)?)));
    found.max_by_key(|x| x.1)
}

/// The things named in the part of word `i`.
fn things_beside(r: &Reader, i: usize) -> bool {
    (0..r.t.len()).any(|k| r.same_part(k, i) && thing_at(r, k).is_some())
}

/// A heavy thing the client speaks of (PR 4.8): `loads.extra` writes it down.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct HeavyThing {
    pub kind: ThingKind,
    /// The part of the sentence that names it, in the words of the client.
    pub quote: String,
}

/// The heavy things the words of a client name and do not refuse.
pub fn heavy_things(text: &str) -> Vec<HeavyThing> {
    let t = tokens(text);
    let r = Reader {
        text,
        used: vec![false; t.len()],
        t,
    };
    let mut out: Vec<HeavyThing> = Vec::new();
    let mut from = 0;
    for i in 0..r.t.len() {
        if i < from {
            continue;
        }
        let Some((kind, end)) = thing_at(&r, i) else {
            continue;
        };
        from = end + 1;
        if refusal_around(&r, i).is_some() || refusal_around(&r, end).is_some() {
            continue;
        }
        let part: Vec<usize> = (0..r.t.len()).filter(|&k| r.same_part(k, i)).collect();
        let quote = r.quote(part[0], part[part.len() - 1]);
        if !out.iter().any(|x| x.kind == kind && x.quote == quote) {
            out.push(HeavyThing { kind, quote });
        }
    }
    out
}

/// Whether every part of `text` names a heavy thing: then the words are no wish of the brief.
pub fn only_heavy_things(text: &str) -> bool {
    let t = tokens(text);
    let r = Reader {
        text,
        used: vec![false; t.len()],
        t,
    };
    !r.t.is_empty() && (0..r.t.len()).all(|i| things_beside(&r, i))
}

/// The words of a refusal around word `i` in its part, with the word: a phrase of
/// `refuse.before` that ends right before it or one word before it ("without a garage",
/// "remove the big study"), unless a room stands right before the phrase ("a bedroom
/// without its bathroom" is a bedroom, not a refusal of bathrooms); or a phrase of
/// `refuse.after` right after it or one word after it ("the study is not needed", "the
/// study we do not need").
fn refusal_around(r: &Reader, i: usize) -> Option<(usize, usize)> {
    let ws = words();
    for p in &ws.refuse.before {
        let len = p.split_whitespace().count();
        for gap in 0..=1 {
            let Some(start) = i.checked_sub(len + gap) else {
                continue;
            };
            if phrase_at(r, start, i, p) != Some(i - gap - 1) {
                continue;
            }
            let after_room =
                start > 0 && r.same_part(start - 1, i) && room_of_word(r.w(start - 1)).is_some();
            if !after_room {
                return Some((start, i));
            }
        }
    }
    for p in &ws.refuse.after {
        for gap in 0..=1 {
            if let Some(end) = phrase_at(r, i + 1 + gap, i, p) {
                return Some((i, end));
            }
        }
    }
    None
}

/// Refusals (PR 3.12): a room or a wish with words of refusal around it is refused, not
/// wanted, and its words are read.
fn refusals(r: &mut Reader, f: &mut BriefFacts) {
    let ws = words();
    for i in 0..r.t.len() {
        if r.used[i] {
            continue;
        }
        let room = room_of_word(r.w(i)).map(|(k, _)| k);
        let feature = stem_value(&ws.features, r.w(i));
        if room.is_none() && feature.is_none() {
            continue;
        }
        let Some((a, b)) = refusal_around(r, i) else {
            continue;
        };
        let quote = r.quote(a, b);
        match (room, feature) {
            (Some(k), _) => {
                if !f.refused_rooms.iter().any(|s| s.value == k) {
                    f.refused_rooms.push(Said::new(k, &quote));
                }
            }
            (None, Some(x)) => {
                if !f.refused_features.iter().any(|s| s.value == x) {
                    f.refused_features.push(Said::new(x, &quote));
                }
            }
            (None, None) => continue,
        }
        r.mark(a, b);
    }
}

/// How many people will live in the house (PR 8.2), by the longest phrase of `occupants`
/// around a number: "a family of 4", "there are four of us". Nothing is guessed: how many a
/// couple with two children are, and who of the guests stays, is left to the model.
fn occupants(r: &mut Reader, f: &mut BriefFacts) {
    let people = |w: &str| {
        // "4-\u{445}" of a family of four: the number before its ending.
        let bare = w
            .split_once('-')
            .filter(|(_, end)| end.chars().count() <= 2);
        let n = number(bare.map_or(w, |(n, _)| n))?;
        (n.fract() == 0.0 && (1.0..=20.0).contains(&n)).then_some(n as u8)
    };
    for i in 0..r.t.len() {
        let Some(n) = people(r.w(i)).filter(|_| !r.used[i]) else {
            continue;
        };
        let around = |p: &String| -> Option<(usize, usize)> {
            let (before, after) = p.split_once('#')?;
            let start = i.checked_sub(before.split_whitespace().count())?;
            if start < i && phrase_at(r, start, i, before) != Some(i - 1) {
                return None;
            }
            let last = after.ends_with('.');
            let end = match after.trim_end_matches('.').trim() {
                "" => i,
                words => phrase_at(r, i + 1, i, words)?,
            };
            let over = end + 1 >= r.t.len()
                || !r.same_part(end + 1, i)
                || exact(&words().joins, r.w(end + 1));
            (!last || over).then_some((start, end))
        };
        let found = words().occupants.iter().filter_map(around);
        if let Some((a, b)) = found.max_by_key(|(a, b)| b - a) {
            f.occupants.push(Said::new(n, &r.quote(a, b)));
            r.mark(a, b);
        }
    }
}

/// The storey each word is on (PR 3.17). A phrase of a storey after the rooms it is said
/// of ("the living room on the ground floor, the bedrooms upstairs") holds for them: the
/// rooms before it in its part of the sentence, after the phrase before it; in Chinese
/// and Thai, which need no commas, the rooms right before a word of place
/// (`after_rooms`: "\u{5728}", "\u{e2d}\u{e22}\u{e39}\u{e48}") and those joined to
/// them. Any other phrase holds forward in its sentence until the next phrase, and
/// backward within its part for the rooms nothing else placed. Also the words of the
/// phrases themselves: the number of "storey 2" counts no rooms.
fn storeys_of_words(r: &Reader) -> (Vec<Option<u8>>, Vec<bool>) {
    let ws = words();
    let n = r.t.len();
    let mut floor: Vec<Option<u8>> = vec![None; n];
    let mut phrases: Vec<(usize, usize, u8)> = Vec::new();
    for i in 0..n {
        if let Some((v, end)) = floor_at(r, i) {
            if phrases.last().is_none_or(|p| p.1 < i) {
                phrases.push((i, end, v));
            }
        }
    }
    let room = |k: usize| room_of_word(r.w(k)).is_some();
    // Where the words of phrase `x` begin: after the phrase before it, in its sentence.
    let low = |x: usize| {
        let i = phrases[x].0;
        let start = (0..i)
            .rev()
            .take_while(|&k| r.same_sentence(k, i))
            .last()
            .unwrap_or(i);
        if x == 0 {
            start
        } else {
            start.max(phrases[x - 1].1 + 1)
        }
    };
    let mut after = vec![false; phrases.len()];
    for (x, &(i, _, v)) in phrases.iter().enumerate() {
        let lo = low(x);
        if i > lo && exact(&ws.after_rooms, r.w(i - 1)) {
            // Chinese and Thai: the rooms before the word of place, joined by "and". Words
            // of place may follow each other ("is on").
            let mut k = i - 1;
            while k > lo && exact(&ws.after_rooms, r.w(k - 1)) {
                k -= 1;
            }
            while k > lo {
                let mut j = k - 1;
                while j > lo && (count(r.w(j)).is_some() || exact(&ws.classifiers, r.w(j))) {
                    j -= 1;
                }
                if !room(j) {
                    break;
                }
                floor[j] = Some(v);
                after[x] = true;
                while j > lo && (count(r.w(j - 1)).is_some() || exact(&ws.classifiers, r.w(j - 1)))
                {
                    j -= 1;
                }
                if j > lo && exact(&ws.joins, r.w(j - 1)) {
                    k = j - 1;
                } else {
                    break;
                }
            }
        } else if !r.w(i).chars().any(crate::data::unspaced)
            && (lo..i).any(|k| r.same_part(k, i) && room(k))
        {
            for k in (lo..i).filter(|k| r.same_part(*k, i)) {
                floor[k] = Some(v);
            }
            after[x] = true;
        }
    }
    for (x, &(i, end, v)) in phrases.iter().enumerate() {
        if after[x] {
            continue;
        }
        for (k, slot) in floor.iter_mut().enumerate().skip(end + 1) {
            if !r.same_sentence(i, k) || phrases.iter().any(|&(p, _, _)| p == k) {
                break;
            }
            slot.get_or_insert(v);
        }
    }
    for (x, &(i, _, v)) in phrases.iter().enumerate() {
        let lo = low(x);
        if after[x] {
            continue;
        }
        for k in (lo..i).rev() {
            if !r.same_part(k, i) {
                break;
            }
            floor[k].get_or_insert(v);
        }
    }
    let mut in_phrase = vec![false; n];
    for &(i, end, _) in &phrases {
        in_phrase[i..=end].fill(true);
    }
    (floor, in_phrase)
}

/// The groups of rooms: a room word with its number, area and storey. A room word
/// without a number is a new group only the first time its kind is named; after a word
/// of together or apart, or after "with", it names a room, it does not add one.
fn rooms(r: &mut Reader, f: &mut BriefFacts, known: &[RoomKind]) {
    let ws = words();
    let n = r.t.len();
    let (floor, in_phrase) = storeys_of_words(r);
    let prepositions = ["\u{0441}", "\u{0441}\u{043e}", "with", "to", "from", "of"];
    let mut seen: Vec<RoomKind> = Vec::new();
    #[allow(clippy::needless_range_loop)] // `i` indexes the words, the marks and the storeys
    for i in 0..n {
        if r.used[i] {
            continue;
        }
        // A room of two words is read at its last word ("living rooms" in the Russian sense,
        // PR 3.12).
        let phrase = ws.room_phrases.iter().find_map(|p| {
            let len = p.words.split_whitespace().count();
            let start = (i + 1).checked_sub(len)?;
            (start < i
                && phrase_at(r, start, i, &p.words) == Some(i)
                && (start..i).all(|k| !r.used[k]))
            .then_some((p.kind, start))
        });
        // A phrase wins over its last word: "medio ba\u{f1}o" is a toilet (PR 3.17).
        // "3 bed 2 bath": a word that names a room only right after a number (PR 3.17).
        let counted = || {
            let after_number = i > 0 && r.same_part(i - 1, i) && count(r.w(i - 1)).is_some();
            ws.count_rooms
                .iter()
                .find(|(w, _)| after_number && w == r.w(i))
                .map(|(_, k)| (*k, None))
        };
        let Some((kind, name)) = phrase
            .map(|(k, _)| (k, None))
            .or_else(|| room_of_word(r.w(i)))
            .or_else(counted)
        else {
            continue;
        };
        let i0 = phrase.map_or(i, |(_, start)| start);
        let prev = (i0 > 0 && r.same_part(i0 - 1, i)).then(|| r.w(i0 - 1).to_string());
        let after_link = (i.saturating_sub(3)..i)
            .filter(|&k| r.same_part(k, i))
            .any(|k| stem_value(&ws.links, r.w(k)).is_some());
        // "A kitchen with a living room" names a room near another; "a house with a living
        // room" names a room (PR 3.12).
        let after_house = i >= 2 && r.same_part(i - 2, i) && exact(&ws.house_words, r.w(i - 2));
        let with = prev.as_deref().is_some_and(|p| prepositions.contains(&p));
        if after_link || (with && !after_house) {
            continue;
        }
        // "A tank in the bathroom upstairs": the room is the place of a heavy thing, and the
        // brief has one (PR 4.8).
        let placed = (i0.saturating_sub(4)..i0)
            .filter(|&k| r.same_part(k, i))
            .any(|k| exact(&ws.place_words, r.w(k)));
        if placed && known.contains(&kind) && things_beside(r, i) {
            continue;
        }
        // The number before the word (one word may stand between), or right after it; a
        // room of two words is quoted whole (PR 3.17).
        let mut first = i0;
        let mut c = None;
        for back in 1..=2 {
            if i0 < back || !r.same_part(i0 - back, i) || r.used[i0 - back] || in_phrase[i0 - back]
            {
                break;
            }
            if let Some(v) = count(r.w(i0 - back)) {
                c = Some(v);
                first = i0 - back;
                break;
            }
        }
        let mut last = i;
        if c.is_none() && i + 1 < n && r.same_part(i, i + 1) && !r.used[i + 1] && !in_phrase[i + 1]
        {
            let is_area = r.area_at(i + 1).is_some();
            if let (Some(v), false) = (count(r.w(i + 1)), is_area) {
                c = Some(v);
                last = i + 1;
            }
        }
        if c.is_none() && seen.contains(&kind) {
            continue;
        }
        // The area of one room: a number and a unit a few words on.
        let mut area = None;
        for j in last + 1..n.min(last + 5) {
            if !r.same_part(i, j) || r.used[j] || room_of_word(r.w(j)).is_some() {
                break;
            }
            if let Some((v, u)) = r.area_at(j) {
                area = Some(v);
                last = u;
                break;
            }
        }
        seen.push(kind);
        // A room of kind other is named by its word ("ห้องพระ", a Thai prayer room).
        let name = name.map(str::to_string).or_else(|| {
            (kind == RoomKind::Other).then(|| r.text[r.t[i].start..r.t[i].end].to_string())
        });
        let group = RoomSaid {
            kind,
            count: Some(c.unwrap_or(1)),
            of_them: None,
            name,
            floor: floor[i],
            area_m2: area,
            area_bound: None,
            ensuite: None,
            daylight: None,
            glazing: None,
            double_height: None,
            source: Quote::new(&r.quote(first, last)),
        };
        f.rooms.push(group);
        r.mark(first, last);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_english_brief() {
        let text = "We want a two-storey house of about 160 m2 on a plot 20 by 35 m, \
                    entrance from the west. Downstairs a living room 30 m2, a kitchen and \
                    a study, upstairs three bedrooms of 14 m2 and two bathrooms. The kitchen \
                    next to the living room. Gable roof, a pool. Budget 5 million baht.";
        let f = parse_fallback(text);
        assert_eq!(f.levels_count, vec![Said::new(2, "two-storey")]);
        assert_eq!(
            f.entry_side,
            vec![Said::new(Side::W, "entrance from the west")]
        );
        let plot = Plot {
            width_m: 20.0,
            depth_m: 35.0,
        };
        assert_eq!(f.plot, vec![Said::new(plot, "plot 20 by 35 m")]);
        assert_eq!(
            f.total_area_m2,
            vec![Said::new(160.0, "house of about 160 m2")]
        );
        type Row<'a> = (RoomKind, u8, Option<u8>, Option<f64>, &'a str);
        let rooms: Vec<Row> = f
            .rooms
            .iter()
            .map(|g| {
                let n = g.count.unwrap_or(0);
                (g.kind, n, g.floor, g.area_m2, g.source.quote.as_str())
            })
            .collect();
        assert_eq!(
            rooms,
            vec![
                (
                    RoomKind::Living,
                    1,
                    Some(1),
                    Some(30.0),
                    "living room 30 m2"
                ),
                (RoomKind::Kitchen, 1, Some(1), None, "kitchen"),
                (RoomKind::Office, 1, Some(1), None, "study"),
                (
                    RoomKind::Bedroom,
                    3,
                    Some(2),
                    Some(14.0),
                    "three bedrooms of 14 m2"
                ),
                (RoomKind::Bathroom, 2, Some(2), None, "two bathrooms"),
            ]
        );
        assert_eq!(f.links.len(), 1);
        assert_eq!(
            (f.links[0].a, f.links[0].b, f.links[0].rel),
            (RoomKind::Kitchen, RoomKind::Living, AdjacencyRule::Prefer)
        );
        assert_eq!(f.links[0].source.quote, "kitchen next to the living");
        assert_eq!(f.roof[0].value.kind, RoofWishKind::Gable);
        assert_eq!(f.features, vec![Said::new(Feature::Pool, "pool")]);
        assert_eq!(f.budget[0].value.total, 5_000_000.0);
        assert_eq!(f.budget[0].value.currency, Currency::Thb);
        // Every quote stands in the text as it is.
        let v = serde_json::to_value(&f).unwrap();
        assert!(sikkatu_llm::quote_problems(&v, text).is_empty());
    }

    /// The kind of a roof and its slope (PR 5.7): the degrees beside it or after a word of
    /// slope, not those of the plot or of the way the house stands.
    #[test]
    fn a_roof_and_its_slope() {
        use RoofWishKind::{Flat, Gable, Hip};
        for (text, kind, slope) in [
            ("A gable roof with a slope of 30 degrees.", Gable, Some(30.0)),
            ("A hip roof, pitch 22.5\u{b0}.", Hip, Some(22.5)),
            ("A 35-degree gable roof.", Gable, Some(35.0)),
            ("A flat roof, the house turned by 30 degrees.", Flat, None),
            ("A plot with a slope of 5 degrees and a hip roof.", Hip, None),
            ("A hip roof and a plot with a slope of 5 degrees.", Hip, None),
            // Russian: a gable with a slope of 30 degrees; a pyramid, "the angle of its
            // slope 25".
            ("\u{41a}\u{440}\u{44b}\u{448}\u{430} \u{434}\u{432}\u{443}\u{441}\u{43a}\u{430}\u{442}\u{43d}\u{430}\u{44f} \u{441} \u{443}\u{43a}\u{43b}\u{43e}\u{43d}\u{43e}\u{43c} 30 \u{433}\u{440}\u{430}\u{434}\u{443}\u{441}\u{43e}\u{432}.", Gable, Some(30.0)),
            ("\u{428}\u{430}\u{442}\u{440}\u{43e}\u{432}\u{430}\u{44f} \u{43a}\u{440}\u{44b}\u{448}\u{430}, \u{443}\u{433}\u{43e}\u{43b} \u{43d}\u{430}\u{43a}\u{43b}\u{43e}\u{43d}\u{430} 25\u{b0}.", Hip, Some(25.0)),
            // Spanish: "of two waters with a slope of 30 degrees"; "of four waters".
            ("Techo a dos aguas con pendiente de 30 grados.", Gable, Some(30.0)),
            ("Techo a cuatro aguas.", Hip, None),
            // Chinese and Thai: a gable, a hip, both with a slope of 30 degrees.
            ("\u{53cc}\u{5761}\u{5c4b}\u{9876}\u{ff0c}\u{5761}\u{5ea6}30\u{5ea6}\u{3002}", Gable, Some(30.0)),
            ("\u{e2b}\u{e25}\u{e31}\u{e07}\u{e04}\u{e32}\u{e1b}\u{e31}\u{e49}\u{e19}\u{e2b}\u{e22}\u{e32} \u{e04}\u{e27}\u{e32}\u{e21}\u{e25}\u{e32}\u{e14} 30 \u{e2d}\u{e07}\u{e28}\u{e32}", Hip, Some(30.0)),
        ] {
            let f = parse_fallback(text);
            let v = serde_json::to_value(&f).unwrap();
            assert!(sikkatu_llm::quote_problems(&v, text).is_empty(), "{text}");
            let roof: Vec<_> = f.roof.iter().map(|r| &r.value).collect();
            let mut want = RoofSaid::of(kind);
            want.slope_deg = slope;
            assert_eq!(roof, [&want], "{text}");
        }
    }

    /// What else is said of a roof (PR 5.7): every part a statement of its own, in the words of
    /// the user; the brief puts them together.
    #[test]
    fn the_eaves_the_edges_and_the_height_of_a_roof() {
        use RoofPart::*;
        use RoofWishKind::{Any, Gable, Hip};
        let of = |text: &str| -> Vec<RoofSaid> {
            let f = parse_fallback(text);
            let v = serde_json::to_value(&f).unwrap();
            assert!(sikkatu_llm::quote_problems(&v, text).is_empty(), "{text}");
            assert!(crate::numbers::number_problems(&v, "").is_empty(), "{text}");
            f.roof.into_iter().map(|r| r.value).collect()
        };
        let said = |kind, deg| RoofSaid {
            slope_deg: deg,
            ..RoofSaid::of(kind)
        };
        let any = |what, n| RoofSaid::of(Any).and(what, n);
        for (text, want) in [
            (
                "A hip roof, slope 35 degrees, 20 degrees at the edges. Eaves of 60 cm.",
                vec![
                    said(Hip, Some(35.0)),
                    any(OverhangM, Some(0.6)),
                    any(EdgeSlopeDeg, Some(20.0)),
                ],
            ),
            (
                "The roof with short eaves, no higher than 8 m.",
                vec![any(TopM, Some(8.0)), any(ShortEaves, None)],
            ),
            (
                "A gable roof. Toward the edges it is gentler.",
                vec![said(Gable, None), any(GentleEdges, None)],
            ),
            (
                "The roof no higher than 8 m.",
                vec![any(TopM, Some(8.0))],
            ),
            (
                "Shorter eaves, 50 cm.",
                vec![any(OverhangM, Some(0.5))],
            ),
            // Russian: "A hip roof. At the edges gentler, 15 degrees in a band of 2 m, eaves
            // 50 cm"; "The slope of the roof 25 degrees"; "The eaves shorter".
            (
                "\u{41a}\u{440}\u{44b}\u{448}\u{430} \u{432}\u{430}\u{43b}\u{44c}\u{43c}\u{43e}\u{432}\u{430}\u{44f}. \u{423} \u{43a}\u{440}\u{430}\u{451}\u{432} \u{43f}\u{43e}\u{43b}\u{43e}\u{436}\u{435}, 15 \u{433}\u{440}\u{430}\u{434}\u{443}\u{441}\u{43e}\u{432} \u{43f}\u{43e}\u{43b}\u{43e}\u{441}\u{43e}\u{439} 2 \u{43c}. \u{421}\u{432}\u{435}\u{441} 50 \u{441}\u{43c}.",
                vec![
                    said(Hip, None),
                    any(OverhangM, Some(0.5)),
                    any(EdgeSlopeDeg, Some(15.0))
                        .and(GentleEdges, None)
                        .and(EdgeM, Some(2.0)),
                ],
            ),
            (
                "\u{423}\u{43a}\u{43b}\u{43e}\u{43d} \u{43a}\u{440}\u{44b}\u{448}\u{438} 25 \u{433}\u{440}\u{430}\u{434}\u{443}\u{441}\u{43e}\u{432}.",
                vec![said(Any, Some(25.0))],
            ),
            (
                "\u{421}\u{432}\u{435}\u{441}\u{44b} \u{43f}\u{43e}\u{43a}\u{43e}\u{440}\u{43e}\u{447}\u{435}.",
                vec![any(ShortEaves, None)],
            ),
            // The edge of a plot is no edge of a roof.
            ("The house at the edge of the plot, 15 degrees to the road.", vec![]),
        ] {
            assert_eq!(of(text), want, "{text}");
        }
    }

    /// The shape of the house and where its yard looks, in five languages (PR 5.7): the
    /// shape of the plot is not that of the house, and the words of every choice the program
    /// offers are read.
    #[test]
    fn the_shape_of_the_house_and_its_yard() {
        type Row = (Option<FootprintShape>, Option<YardWish>);
        #[derive(Deserialize)]
        struct Case {
            text: String,
            said: Vec<Row>,
        }
        let of = |text: &str| -> Vec<Row> {
            let f = parse_fallback(text);
            let v = serde_json::to_value(&f).unwrap();
            assert!(sikkatu_llm::quote_problems(&v, text).is_empty(), "{text}");
            assert!(crate::numbers::number_problems(&v, "").is_empty(), "{text}");
            let all = f.footprint.into_iter().map(|s| s.value);
            all.map(|v| (v.shape, v.yard)).collect()
        };
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../tests/briefs/shape_words.json")).unwrap();
        for c in &cases {
            assert_eq!(of(&c.text), c.said, "{}", c.text);
        }
        let asked = ["shape", "shape_two"];
        for (lang, key) in (Lang::ALL.iter()).flat_map(|l| asked.map(|k| (*l, k))) {
            let q = sikkatu_model::lang::with(lang, || {
                crate::data::defaults_texts().questions[key].clone()
            });
            for o in &q.options {
                let said = of(&o.label);
                let shape = said.iter().find_map(|s| s.0).unwrap();
                let yard = said.iter().find_map(|s| s.1);
                let name = |v: serde_json::Value| v.as_str().unwrap().to_string();
                let mut key = name(serde_json::to_value(shape).unwrap());
                if let Some(y) = yard {
                    key = format!("{key}-{}", name(serde_json::to_value(y).unwrap()));
                }
                assert_eq!(o.value, serde_json::json!(key), "{}", o.label);
            }
        }
    }

    /// What the terraces on the wings of a U are paved with, by the words of every choice the
    /// program offers (PR 5.7).
    #[test]
    fn the_paving_of_the_terraces() {
        let of = |text: &str| -> Vec<Paving> {
            let f = parse_fallback(text);
            let v = serde_json::to_value(&f).unwrap();
            assert!(sikkatu_llm::quote_problems(&v, text).is_empty(), "{text}");
            let more = f.roof.iter().flat_map(|s| s.value.more.iter());
            more.filter_map(|m| m.what.paving()).collect()
        };
        for lang in Lang::ALL {
            let q = sikkatu_model::lang::with(lang, || {
                crate::data::defaults_texts().questions["paving"].clone()
            });
            for (o, p) in q.options.iter().zip(Paving::ALL) {
                assert_eq!(of(&o.label), [p], "{}", o.label);
                assert_eq!(o.value, serde_json::json!(p.as_str()));
            }
            // The last of them is named in the question itself: a question has four answers.
            let named = of(&q.text);
            assert_eq!(named.last(), Some(&Paving::Polyurethane), "{}", q.text);
        }
        // A floor of concrete in a house is no paving of a terrace.
        assert!(of("The ground floor has a concrete floor.").is_empty());
    }

    /// Pesos and yuan (PR 3.17): a dollar sign in Mexican words is a peso, the sign may
    /// stand before the sum, and the Chinese ten thousand is a multiplier.
    #[test]
    fn pesos_and_yuan_are_read() {
        let budget = |text: &str| {
            let f = parse_fallback(text);
            let v = serde_json::to_value(&f).unwrap();
            assert!(sikkatu_llm::quote_problems(&v, text).is_empty(), "{text}");
            f.budget
                .iter()
                .map(|b| (b.value.total, b.value.currency))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            budget("Tengo un terreno de 8x16, presupuesto de $1,250,000 para la casa."),
            [(1_250_000.0, Currency::Mxn)]
        );
        assert_eq!(
            budget("Presupuesto de 2,500,000 pesos."),
            [(2_500_000.0, Currency::Mxn)]
        );
        assert_eq!(
            budget("Budget $450,000 for the house."),
            [(450_000.0, Currency::Usd)]
        );
        assert_eq!(
            budget("\u{9884}\u{7b97}30\u{4e07}\u{5143}\u{3002}"),
            [(300_000.0, Currency::Cny)]
        );
    }

    #[test]
    fn tokens_keep_decimals_and_units() {
        let t = tokens("A plot 12,5 x 30 m; 18x32m, 40 m\u{00b2}.");
        let w: Vec<&str> = t.iter().map(|x| x.w.as_str()).collect();
        assert_eq!(
            w,
            [
                "a",
                "plot",
                "12,5",
                "x",
                "30",
                "m",
                "18x32m",
                "40",
                "m\u{00b2}"
            ]
        );
        assert_eq!((t[5].sentence, t[6].sentence), (0, 1));
        assert_eq!(by_in_word("18x32m"), Some((18.0, 32.0)));
        assert_eq!(number("12,5"), Some(12.5));
        assert_eq!(number("three"), Some(3.0));
    }

    /// PR 3.10: the plot and the setback in millimetres or centimetres come as metres;
    /// what is still beyond the limits of a reply the operation leaves out.
    #[test]
    fn millimetres_and_centimetres_are_metres() {
        let f = parse_fallback("Plot 20000 by 30000 mm, entry from the south. Setback 300 cm.");
        assert_eq!(f.plot[0].value.width_m, 20.0);
        assert_eq!(f.plot[0].value.depth_m, 30.0);
        assert_eq!(f.plot[0].source.quote, "Plot 20000 by 30000 mm");
        assert_eq!(f.setback_m[0].value, 3.0);
        assert_eq!(by_in_word("20000x30000mm"), Some((20.0, 30.0)));
        assert_eq!(by_in_word("2000x3000cm"), Some((20.0, 30.0)));
        // A unit given once is the unit of both numbers.
        let f = parse_fallback("Plot 15000 by 10 m.");
        assert_eq!(f.plot[0].value.width_m, 15000.0);
        let mut f = f;
        let left = crate::limits::take_within_limits(&mut f);
        assert_eq!(left[0].quote, "Plot 15000 by 10 m");
        assert!(f.plot.is_empty());
    }
}

#[cfg(test)]
mod phrases {
    use super::*;
    use serde_json::{json, Value};

    /// What the fallback reads in one field, as `tests/fallback/phrases.tsv` writes it.
    fn field(text: &str, f: &BriefFacts, name: &str) -> Value {
        match name {
            "rooms" => json!(f
                .rooms
                .iter()
                .map(|g| json!([kind_key(g.kind), g.count.unwrap_or(1)]))
                .collect::<Vec<_>>()),
            "areas" => json!(f.rooms.iter().filter_map(|g| g.area_m2).collect::<Vec<_>>()),
            "levels_count" => json!(f.levels_count.iter().map(|s| s.value).collect::<Vec<_>>()),
            "entry_side" => {
                let sides: Vec<Side> = f.entry_side.iter().map(|s| s.value).collect();
                serde_json::to_value(sides).expect("sides serialize")
            }
            "notes" => json!(f.notes.iter().map(|s| s.value.clone()).collect::<Vec<_>>()),
            // The same words said to a brief that has rooms of these kinds.
            "rooms_again" => {
                let known = [RoomKind::Bathroom, RoomKind::Living, RoomKind::Office];
                field(text, &parse_fallback_for(text, &known), "rooms")
            }
            "unread" => json!(unread(text, f)),
            "things" => json!(heavy_things(text)
                .iter()
                .map(|t| json!([t.kind, t.quote]))
                .collect::<Vec<_>>()),
            "refused_rooms" => json!(f
                .refused_rooms
                .iter()
                .map(|s| kind_key(s.value))
                .collect::<Vec<_>>()),
            "refused_features" => serde_json::to_value(
                f.refused_features
                    .iter()
                    .map(|s| s.value)
                    .collect::<Vec<_>>(),
            )
            .expect("features serialize"),
            "total_area_m2" => {
                json!(f.total_area_m2.iter().map(|s| s.value).collect::<Vec<_>>())
            }
            "plot" => json!(f
                .plot
                .iter()
                .map(|s| json!([s.value.width_m, s.value.depth_m]))
                .collect::<Vec<_>>()),
            "footprint" => json!(f
                .footprint
                .iter()
                .map(|s| json!([s.value.max_area_m2, s.value.max_side_m]))
                .collect::<Vec<_>>()),
            other => panic!("no field {other}"),
        }
    }

    fn kind_key(k: RoomKind) -> String {
        serde_json::to_value(k)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default()
    }

    /// Numbers agree to the millionth; the rest exactly.
    fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => {
                (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-6
            }
            (Value::Array(x), Value::Array(y)) => {
                x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
            }
            _ => a == b,
        }
    }

    /// The turns of words of the review the fallback did not read (PR 3.12), each as the
    /// table says.
    #[test]
    fn the_turns_of_the_review() {
        let table = include_str!("../../tests/fallback/phrases.tsv");
        let mut rows = 0;
        for line in table
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            let cols: Vec<&str> = line.split('\t').collect();
            let [text, name, want] = cols[..] else {
                panic!("three columns: {line}");
            };
            let want: Value = serde_json::from_str(want).expect("JSON");
            let got = field(text, &parse_fallback(text), name);
            assert!(
                same(&got, &want),
                "{text} / {name}: {got} instead of {want}"
            );
            rows += 1;
        }
        assert_eq!(rows, 55);
    }
}

#[cfg(test)]
mod beside {
    use super::*;
    use crate::apply::{apply, Lang};
    use sikkatu_model::{Project, Timestamp, Title, Uuid};

    /// A reply of nothing but yes or no names no fact; one with a fact does (PR 3.12).
    #[test]
    fn only_yes_or_no_says_nothing_of_the_house() {
        for yes in [
            "\u{0414}\u{0430}, \u{0442}\u{0435}\u{043f}\u{0435}\u{0440}\u{044c} \u{0432}\u{0441}\u{0451} \u{0432}\u{0435}\u{0440}\u{043d}\u{043e}.",
            "\u{041d}\u{0435}\u{0442}, \u{043d}\u{0435} \u{0442}\u{0430}\u{043a}.",
            "Yes, that's right",
            "No, not quite.",
            "S\u{00ed}, est\u{00e1} bien",
        ] {
            assert!(only_yes_or_no(yes), "{yes}");
        }
        for fact in [
            "\u{041d}\u{0435}\u{0442}, \u{043a}\u{0443}\u{0445}\u{043d}\u{044f} 25 \u{043c}\u{00b2}",
            "Yes, and a garage",
            "No garage",
            "",
            "3",
        ] {
            assert!(!only_yes_or_no(fact), "{fact}");
        }
    }

    /// How many people will live in the house (PR 8.2): the replies of
    /// `tests/briefs/occupants.json`, each with its language, the number read in it (none
    /// where it speaks of children, storeys or a table) and the words it was read from.
    #[test]
    fn the_people_of_the_house_read_without_a_model() {
        type Row = (Lang, String, Option<u8>, String);
        let text = include_str!("../../tests/briefs/occupants.json");
        let rows: Vec<Row> = serde_json::from_str(text).unwrap();
        for (lang, said, n, quote) in rows {
            let f = sikkatu_model::lang::with(lang, || parse_fallback(&said));
            let read = f.occupants.iter();
            let read: Vec<(u8, &str)> = read.map(|s| (s.value, &*s.source.quote)).collect();
            let want: Vec<(u8, &str)> = n.map(|n| (n, quote.as_str())).into_iter().collect();
            assert_eq!(read, want, "{said}");
        }
    }

    /// Replies in Chinese, Thai and Spanish read without a model, and storeys said after
    /// their rooms in every language (PR 3.17): the cases of
    /// `tests/briefs/fallback_langs.json`, each with its language, what it says, the parts
    /// left unread and the names its rooms take in its language.
    #[test]
    fn replies_in_every_language_read_without_a_model() {
        type RoomRow = (RoomKind, u8, Option<u8>, Option<f64>, Option<String>);
        #[derive(serde::Deserialize)]
        struct Case {
            text: String,
            lang: Lang,
            #[serde(default)]
            levels_count: Vec<u8>,
            #[serde(default)]
            total_area_m2: Vec<f64>,
            #[serde(default)]
            plot: Vec<[f64; 2]>,
            #[serde(default)]
            entry_side: Vec<Side>,
            #[serde(default)]
            rooms: Vec<RoomRow>,
            #[serde(default)]
            features: Vec<Feature>,
            #[serde(default)]
            budget: Vec<f64>,
            #[serde(default)]
            unread: Vec<String>,
            #[serde(default)]
            names: Vec<String>,
        }
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../tests/briefs/fallback_langs.json")).unwrap();
        assert!(cases.len() >= 33);
        for c in cases {
            let t = &c.text;
            assert_eq!(Lang::of(t), c.lang, "{t}");
            let mut f = parse_fallback(t);
            assert_eq!(
                f.levels_count.iter().map(|s| s.value).collect::<Vec<_>>(),
                c.levels_count,
                "{t}"
            );
            assert_eq!(
                f.total_area_m2.iter().map(|s| s.value).collect::<Vec<_>>(),
                c.total_area_m2,
                "{t}"
            );
            assert_eq!(
                f.plot
                    .iter()
                    .map(|s| [s.value.width_m, s.value.depth_m])
                    .collect::<Vec<_>>(),
                c.plot,
                "{t}"
            );
            assert_eq!(
                f.entry_side.iter().map(|s| s.value).collect::<Vec<_>>(),
                c.entry_side,
                "{t}"
            );
            let rooms: Vec<RoomRow> = f
                .rooms
                .iter()
                .map(|g| {
                    (
                        g.kind,
                        g.count.unwrap_or(0),
                        g.floor,
                        g.area_m2,
                        g.name.clone(),
                    )
                })
                .collect();
            assert_eq!(rooms, c.rooms, "{t}");
            assert_eq!(
                f.features.iter().map(|s| s.value).collect::<Vec<_>>(),
                c.features,
                "{t}"
            );
            assert_eq!(
                f.budget.iter().map(|s| s.value.total).collect::<Vec<_>>(),
                c.budget,
                "{t}"
            );
            assert_eq!(unread(t, &f), c.unread, "{t}");
            if c.names.is_empty() {
                continue;
            }
            let mut p = Project::new(
                Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
                Title::parse("t").unwrap(),
                Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
            );
            crate::limits::take_within_limits(&mut f);
            apply(&mut p, &f, 1, c.lang).unwrap();
            let names: Vec<&str> = p.brief.program.iter().map(|r| r.name.as_str()).collect();
            assert_eq!(names, c.names, "{t}");
        }
    }

    /// The owner's description reads without a model too: the area of the kitchen in a
    /// sentence about the kitchen is the kitchen's, not a second area of the house that
    /// made the reading a conflict (PR 3.12).
    #[test]
    fn the_owners_description_reads_without_a_model() {
        let mut p = Project::new(
            Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
            Title::parse("t").unwrap(),
            Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
        );
        let text = include_str!("../../tests/briefs/b20.txt");
        let f = parse_fallback(text);
        let total: Vec<f64> = f.total_area_m2.iter().map(|s| s.value).collect();
        assert_eq!(total, [500.0]);
        let kitchen: Vec<Option<f64>> = f
            .rooms
            .iter()
            .filter(|g| g.kind == RoomKind::Kitchen)
            .map(|g| g.area_m2)
            .collect();
        assert_eq!(kitchen, [Some(20.0)]);
        apply(&mut p, &f, 1, Lang::of(text)).unwrap();
    }

    /// The fallback beside the model names what the model left out: the storeys and the
    /// kitchen of a reply the model read as three bedrooms only; nothing when the model read
    /// all of it, or when the brief had the storeys already (PR 3.12).
    #[test]
    fn what_the_model_left_out_is_named() {
        let p = Project::new(
            Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
            Title::parse("t").unwrap(),
            Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
        );
        let text = "A two-storey house: three bedrooms and a kitchen.";
        let mut model = BriefFacts::default();
        model.rooms.push(RoomSaid {
            kind: RoomKind::Bedroom,
            count: Some(3),
            of_them: None,
            name: None,
            floor: None,
            area_m2: None,
            area_bound: None,
            ensuite: None,
            daylight: None,
            glazing: None,
            double_height: None,
            source: Quote::new("three bedrooms"),
        });
        let mut after = p.clone();
        apply(&mut after, &model, 1, Lang::En).unwrap();
        let m = missed_by_model(&p, &after, text, 1);
        let got: Vec<(&str, &str)> = m
            .iter()
            .map(|m| (m.field.as_str(), m.quote.as_str()))
            .collect();
        assert_eq!(
            got,
            [("levels_count", "two-storey"), ("rooms.kitchen", "kitchen")]
        );
        // Read in full: nothing.
        let mut all = parse_fallback(text);
        crate::limits::take_within_limits(&mut all);
        let mut after = p.clone();
        apply(&mut after, &all, 1, Lang::En).unwrap();
        assert!(missed_by_model(&p, &after, text, 1).is_empty());
        // The storeys in the brief already: the model rightly said nothing of them.
        let mut before = p.clone();
        let mut two = BriefFacts::default();
        two.levels_count.push(Said::new(2, "two storeys"));
        apply(&mut before, &two, 1, Lang::En).unwrap();
        let mut after = before.clone();
        apply(&mut after, &model, 2, Lang::En).unwrap();
        let m = missed_by_model(&before, &after, text, 2);
        assert!(m.iter().all(|m| m.field != "levels_count"), "{m:?}");
    }
}
