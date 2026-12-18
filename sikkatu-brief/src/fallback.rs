// SPDX-License-Identifier: AGPL-3.0-or-later
//! `parse_fallback`: the statements of a simple brief without a language model, with the
//! vocabulary of `data/brief_words.json` and `data/room_names.json` (after HarnessBIM
//! `agents/brief.py` 360-436, `parse_fallback` and `_parse_*`, which keeps the agent
//! working with no key at all). It reads plain turns only: storeys, the plot as
//! `20 x 30 m`, the side of the entry, setbacks, the area of the house, rooms with their
//! number, area and storey, rooms next to each other, the roof, a few wishes and the
//! budget. Every statement quotes the words it was read from, exactly as they stand in
//! the text. What it does not read is left to the model or the agent, never guessed.

use std::sync::OnceLock;

use serde::Deserialize;
use sikkatu_model::{AdjacencyRule, RoofWishKind, RoomKind, Side};

use crate::data::{fold, room_of_word};
use crate::facts::{
    BriefFacts, BudgetSaid, Currency, Feature, LinkSaid, Plot, Quote, RoofSaid, RoomSaid, Said,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Words {
    #[allow(dead_code)]
    note: String,
    numbers: std::collections::BTreeMap<String, u32>,
    levels: Vec<(String, u8)>,
    level_nouns: Vec<String>,
    floors: Vec<(String, u8)>,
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
    roofs: Vec<(String, RoofWishKind)>,
    features: Vec<(String, Feature)>,
    links: Vec<(String, AdjacencyRule)>,
    budget_words: Vec<String>,
    currencies: Vec<(String, Currency)>,
    millions: Vec<String>,
    thousands: Vec<String>,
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
    c.is_alphanumeric() || c == '-' || c == '\'' || c == '²'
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
                out.push(Tok {
                    start,
                    end: start + raw.len(),
                    w: fold(raw),
                    sentence,
                    part,
                });
            }
            i = j + 1;
            continue;
        }
        match c {
            '.' | '!' | '?' | ';' | '\n' => {
                sentence += 1;
                part = 0;
            }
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

/// A number written in digits (`2,5` and `2.5` alike) or in words.
fn number(w: &str) -> Option<f64> {
    if w.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        let t = w.replace(',', ".");
        if t.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return t.parse().ok();
        }
        return None;
    }
    words().numbers.get(w).map(|n| f64::from(*n))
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

    /// A number at `j` followed by an area unit: the area and the index of the unit.
    fn area_at(&self, j: usize) -> Option<(f64, usize)> {
        let v = number(self.w(j))?;
        let u = j + 1;
        (u < self.t.len() && self.same_sentence(j, u) && is_area_unit(self.w(u))).then_some((v, u))
    }
}

/// The statements of `text` that the vocabulary reads.
pub fn parse_fallback(text: &str) -> BriefFacts {
    let ws = words();
    let t = tokens(text);
    let n = t.len();
    let mut r = Reader {
        text,
        used: vec![false; n],
        t,
    };
    let mut f = BriefFacts::default();

    for i in 0..n {
        let w = r.w(i).to_string();
        // Storeys: a word of its own, or a number and "storeys" (not "on the 2nd floor").
        if let Some(v) = stem_value(&ws.levels, &w) {
            f.levels_count.push(Said::new(v, &r.quote(i, i)));
            r.mark(i, i);
            continue;
        }
        if let Some((a, b)) = w.split_once('-') {
            if let (Some(c), true) = (count(a), starts(&ws.level_nouns, b)) {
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
                && starts(&ws.level_nouns, r.w(j))
                && !is_floor_noun(r.w(j))
                && (1..=3).contains(&c)
            {
                f.levels_count.push(Said::new(c, &r.quote(i, j)));
                r.mark(i, j);
            }
        }
    }

    // The entry: "entry ... from the south".
    for i in 0..n {
        if r.used[i] || !starts(&ws.entry_words, r.w(i)) {
            continue;
        }
        if let Some(j) = r.ahead(i, 5, |x| stem_value(&ws.sides, x).is_some()) {
            let side = stem_value(&ws.sides, r.w(j)).expect("found");
            f.entry_side.push(Said::new(side, &r.quote(i, j)));
            r.mark(i, j);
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

    // The roof: a kind of roof next to the word "roof".
    for i in 0..n {
        let Some(kind) = stem_value(&ws.roofs, r.w(i)) else {
            continue;
        };
        let near = (i.saturating_sub(2)..n.min(i + 3))
            .filter(|&j| j != i && r.same_sentence(i, j))
            .find(|&j| starts(&ws.roof_words, r.w(j)));
        if let Some(j) = near {
            let (a, b) = (i.min(j), i.max(j));
            let roof = RoofSaid {
                kind,
                slope_deg: None,
            };
            f.roof.push(Said::new(roof, &r.quote(a, b)));
            r.mark(a, b);
        }
    }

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
            }
        }
        let cur = (last + 1..n.min(last + 3))
            .take_while(|&k| r.same_sentence(last, k))
            .find_map(|k| stem_value(&ws.currencies, r.w(k)).map(|c| (c, k)));
        if let Some((currency, k)) = cur {
            f.budget
                .push(Said::new(BudgetSaid { total, currency }, &r.quote(i, k)));
            r.mark(i, k);
        }
    }

    rooms(&mut r, &mut f);

    // The area of the house: an area left over after the rooms, with a word of the
    // house before it in the sentence.
    for i in 0..n {
        if r.used[i] {
            continue;
        }
        let Some((v, u)) = r.area_at(i) else {
            continue;
        };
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
        if let Some(feature) = stem_value(&ws.features, r.w(i)) {
            if !f.features.iter().any(|s| s.value == feature) {
                f.features.push(Said::new(feature, &r.quote(i, i)));
            }
        }
    }
    f
}

/// The Russian noun of storey in the locative case ("on the floor"): the storey a room is
/// on, not a number of storeys.
fn is_floor_noun(w: &str) -> bool {
    w == "\u{044d}\u{0442}\u{0430}\u{0436}\u{0435}"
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
        if next.is_some_and(|x| starts(&ws.level_nouns, x)) {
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
    None
}

/// The groups of rooms: a room word with its number, area and storey. A room word
/// without a number is a new group only the first time its kind is named; after a word
/// of together or apart, or after "with", it names a room, it does not add one.
fn rooms(r: &mut Reader, f: &mut BriefFacts) {
    let ws = words();
    let n = r.t.len();
    // The storey each word is on: a phrase holds forward in its sentence until the next
    // one, and backward within its part of the sentence.
    let mut floor: Vec<Option<u8>> = vec![None; n];
    let mut phrases = Vec::new();
    for i in 0..n {
        if let Some((v, end)) = floor_at(r, i) {
            phrases.push((i, end, v));
        }
    }
    for &(i, end, v) in &phrases {
        for (k, slot) in floor.iter_mut().enumerate().skip(end + 1) {
            if !r.same_sentence(i, k) || phrases.iter().any(|&(p, _, _)| p == k) {
                break;
            }
            *slot = Some(v);
        }
        for k in (0..i).rev() {
            if !r.same_part(k, i) {
                break;
            }
            floor[k].get_or_insert(v);
        }
    }
    let prepositions = ["\u{0441}", "\u{0441}\u{043e}", "with", "to", "from", "of"];
    let mut seen: Vec<RoomKind> = Vec::new();
    #[allow(clippy::needless_range_loop)] // `i` indexes the words, the marks and the storeys
    for i in 0..n {
        if r.used[i] {
            continue;
        }
        let Some((kind, name)) = room_of_word(r.w(i)) else {
            continue;
        };
        let prev = (i > 0 && r.same_part(i - 1, i)).then(|| r.w(i - 1).to_string());
        let after_link = (i.saturating_sub(3)..i)
            .filter(|&k| r.same_part(k, i))
            .any(|k| stem_value(&ws.links, r.w(k)).is_some());
        if after_link || prev.as_deref().is_some_and(|p| prepositions.contains(&p)) {
            continue;
        }
        // The number before the word (one word may stand between), or right after it.
        let mut first = i;
        let mut c = None;
        for back in 1..=2 {
            if i < back || !r.same_part(i - back, i) || r.used[i - back] {
                break;
            }
            if let Some(v) = count(r.w(i - back)) {
                c = Some(v);
                first = i - back;
                break;
            }
        }
        let mut last = i;
        if c.is_none() && i + 1 < n && r.same_part(i, i + 1) && !r.used[i + 1] {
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
        let group = RoomSaid {
            kind,
            count: Some(c.unwrap_or(1)),
            of_them: None,
            name: name.map(str::to_string),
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
