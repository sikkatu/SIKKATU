// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the cell of a table says, by the kind of its field: `\u{3a6}9.53` is a number of
//! millimetres, `-15 ~ 52` two ends, `168 \u{2264} A < 224` what a row is for, `990\u{d7}1635\u{d7}790` three sides
//! in the order its name tells. The numbers are those the page prints; a value is changed only
//! when it stands in another unit, and then it says so.

use serde_json::{json, Map, Value as Json};
use sikkatu_brief::geology_data::{is_dash, number, numbers_as_printed, round_to};

use crate::kinds::{data, Quantity};

/// A number of a text: its value and where it stands, bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub v: f64,
    pub from: usize,
    pub to: usize,
}

const RAISED: &str = "\u{2070}\u{b9}\u{b2}\u{b3}\u{2074}\u{2075}\u{2076}\u{2077}\u{2078}\u{2079}";

/// `text` without the numbers of notes: the raised ones that are of no unit.
pub fn clean(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let of_unit = "\u{b2}\u{b3}".contains(c) && out.ends_with(['m', 'M', '\u{43c}', '\u{41c}']);
        if !RAISED.contains(c) || of_unit {
            out.push(c);
        }
    }
    let words: Vec<&str> = out.split_whitespace().collect();
    // The raised figure of a cubic metre that stands as a word of its own.
    let mut out = words.join(" ");
    for m in ['m', '\u{43c}'] {
        out = out
            .replace(&format!("{m} 3 /"), &format!("{m}3/"))
            .replace(&format!("{m} 3/"), &format!("{m}3/"));
    }
    out
}

/// Whether there is no value in a cell: nothing, a dash, a word for it.
pub fn is_absent(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    is_dash(&low)
        || ["n/a", "na", "none", "\u{43d}\u{435}\u{442}", "\u{65e0}"].contains(&low.as_str())
}

/// The numbers of `text` with the decimal mark `mark`. A dash before a number is its sign where
/// nothing it could part stands before it.
pub fn numbers(text: &str, mark: char) -> Vec<Found> {
    let mut out = Vec::new();
    let mut at = 0;
    for raw in numbers_as_printed(text) {
        let Some(from) = text[at..].find(&raw).map(|i| i + at) else {
            continue;
        };
        at = from + raw.len();
        let Some(n) = number(&raw, mark) else {
            continue;
        };
        let before = text[..from].trim_end_matches(' ');
        let bare = before.trim_end_matches(['-', '\u{2212}', '\u{2013}']);
        let signed = bare.len() < before.len() && before.len() == from;
        let parts = bare.trim_end().chars().next_back();
        // `\u{43e}\u{442} -40`: after a word by itself the dash is a sign, after `14` or `10 \u{b0}C` it parts two.
        let word = bare.split_whitespace().next_back().unwrap_or_default();
        let alone = bare.ends_with(' ')
            && word.chars().all(char::is_alphabetic)
            && word.chars().count() > 1;
        let parted =
            parts.is_some_and(|c| c.is_alphanumeric() || "%\u{b0})\"".contains(c)) && !alone;
        let minus = signed && !parted;
        out.push(Found {
            v: if minus { -n.v } else { n.v },
            from: if minus { bare.len() } else { from },
            to: at,
        });
    }
    out
}

/// The words a unit can be, in the order they stand in `text`: `(mm OD)`, `, \u{43c}\u{43c}`, `(\u{d7} 100W)`.
fn words(text: &str) -> Vec<String> {
    let text = text
        .replace(" /", "/")
        .replace("/ ", "/")
        .replace(" (A)", "(A)");
    let text = text.replace("\u{d7} ", "\u{d7}");
    let split = |c: char| c.is_whitespace() || "[]:;,=".contains(c);
    let mut out: Vec<String> = Vec::new();
    for w in text.split(split) {
        // `(mm)` and `mm)` as `mm`, but `dB(A)` whole.
        let mut w = w;
        if !(w.contains('(') && w.contains(')') && !w.starts_with('(')) {
            w = w.trim_matches(['(', ')']);
        }
        let w = w.trim_start_matches(['(']).trim_end_matches(['.', '*']);
        if !w.is_empty() {
            out.push(w.to_string());
        }
    }
    out
}

/// The unit of `q` in `text`: the last word that is one.
pub fn unit_in(q: &Quantity, text: &str) -> Option<f64> {
    words(&clean(text)).iter().rev().find_map(|w| q.factor(w))
}

/// Whether `text` is a unit and nothing else.
pub fn is_unit(text: &str) -> bool {
    let all = || data().quantities.values();
    let t = clean(text);
    let whole = t.replace(' ', "");
    if t.is_empty() || t.chars().count() > 12 {
        return false;
    }
    let extra = ["v/n/hz", "v/ph/hz", "hz", "r/min", "rpm", "pieces", "kw/kw"];
    all().any(|q| q.factor(&whole).is_some()) || extra.contains(&whole.to_lowercase().as_str())
}

/// What stands right after a number: a unit of `q` as its factor, or a unit of something else.
enum After {
    Unit(f64),
    Other,
    Nothing,
}

fn after(q: &Quantity, text: &str, to: usize) -> After {
    let rest = text[to..].trim_start().replace(" (A)", "(A)");
    let rest = rest.trim_start_matches(['\u{b1}']);
    let of = |c: &char| c.is_alphabetic() || "/\u{b0}%\u{b2}\u{b3}\"\u{2103}()23".contains(*c);
    let word: String = rest.chars().take_while(of).collect();
    let mut word = word.trim_end_matches(['/', '(', '2', '3']).to_string();
    let whole: String = rest.chars().take_while(of).collect();
    for w in [
        whole.clone(),
        whole.split('(').next().unwrap_or("").to_string(),
    ] {
        if let Some(f) = q.factor(&w) {
            return After::Unit(f);
        }
    }
    while !word.is_empty() {
        if let Some(f) = q.factor(&word) {
            return After::Unit(f);
        }
        match word.rfind(['/', '(']) {
            Some(at) => word.truncate(at),
            None => break,
        }
    }
    let known = |w: &str| data().quantities.values().any(|q| q.factor(w).is_some());
    let first = whole.split('(').next().unwrap_or("");
    if !first.is_empty() && (known(first) || first.to_lowercase() == "kwh") {
        return After::Other;
    }
    After::Nothing
}

/// A number of a quantity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    pub v: f64,
    /// Whether it was printed in another unit.
    pub changed: bool,
    /// Whether nothing told its unit.
    pub bare: bool,
}

/// The number `n` of `text` as the quantity `q`: in its own unit, else in the one its name or its
/// table tells (`told`). None when it is of another quantity.
pub fn measured(q: &Quantity, text: &str, n: &Found, told: Option<f64>) -> Option<Measured> {
    let factor = match after(q, text, n.to) {
        After::Unit(f) => Some(f),
        After::Other => return None,
        After::Nothing => told,
    };
    let f = factor.unwrap_or(1.0);
    let same = f == 1.0;
    Some(Measured {
        v: if same {
            n.v
        } else {
            round_to(n.v * f, q.places)
        },
        changed: !same,
        bare: factor.is_none() && !q.bare,
    })
}

/// The factor of the unit that stands right after the number `n`; none without one of `q`.
pub fn has_unit(q: &Quantity, text: &str, n: &Found) -> Option<f64> {
    match after(q, text, n.to) {
        After::Unit(f) => Some(f),
        _ => None,
    }
}

/// `v` of a unit that is `f` of the unit of `q`.
pub fn in_unit(q: &Quantity, v: f64, f: f64) -> f64 {
    if f == 1.0 {
        v
    } else {
        round_to(v * f, q.places)
    }
}

/// Whether a thing can be called so: a number alone, or the address of its maker, is no name.
pub fn is_named(text: &str) -> bool {
    let address = |w: &str| w.starts_with("www.") || w.contains("://") || w.contains('@');
    text.chars().any(char::is_alphabetic) && !text.to_lowercase().split_whitespace().any(address)
}

/// What `v` is in the unit of `q` when it is printed in one a thousand times less or more: metres
/// as millimetres, kilowatts as watts.
pub fn in_thousands(q: &Quantity, v: f64) -> impl Iterator<Item = f64> + '_ {
    let known = |f: &f64| q.factors().any(|own| own == *f);
    let of = [0.001, 1000.0].into_iter().filter(known);
    of.map(move |f| in_unit(q, v, f))
}

/// A number as JSON writes it.
pub fn as_json(v: f64) -> Json {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}

const LESS: [char; 2] = ['<', '\u{ff1c}'];
const LESS_OR: [char; 2] = ['\u{2264}', '\u{2266}'];
const MORE: [char; 2] = ['>', '\u{ff1e}'];
const MORE_OR: [char; 2] = ['\u{2265}', '\u{2267}'];

/// The sign of comparison in `text`, turned round when the number stands before it.
fn sign(text: &str, before_it: bool) -> Option<&'static str> {
    let text = text.replace("<=", "\u{2264}").replace("=<", "\u{2264}");
    let text = text.replace(">=", "\u{2265}").replace("=>", "\u{2265}");
    let at = |of: &[char]| text.contains(of);
    // `below` says that the thing is less than the number.
    let (below, to, above, from) = (at(&LESS), at(&LESS_OR), at(&MORE), at(&MORE_OR));
    match (below, to, above, from) {
        (true, ..) => Some(if before_it { "above" } else { "below" }),
        (_, true, ..) => Some(if before_it { "from" } else { "to" }),
        (_, _, true, _) => Some(if before_it { "below" } else { "above" }),
        (.., true) => Some(if before_it { "to" } else { "from" }),
        _ => None,
    }
}

/// How much a pipe falls: `1:100`, `1/50`, `1%`, `1 in 80`, `20 mm/m`, as the part of one.
pub fn slope(text: &str, mark: char) -> Option<f64> {
    let text = clean(text);
    let all = numbers(&text, mark);
    let part = |v: f64| round_to(v, 5);
    for (i, n) in all.iter().enumerate() {
        let rest = text[n.to..].trim_start();
        if rest.starts_with('%') {
            return Some(part(n.v / 100.0));
        }
        if rest.starts_with("mm/m") || rest.starts_with("\u{43c}\u{43c}/\u{43c}") {
            return Some(part(n.v / 1000.0));
        }
        let Some(next) = all.get(i + 1).filter(|b| n.v == 1.0 && b.v > 4.0) else {
            continue;
        };
        if [":", "/", "in", "\u{2236}"].contains(&text[n.to..next.from].trim()) {
            return Some(part(1.0 / next.v));
        }
    }
    None
}

/// What a row is for: `< 168`, `168 \u{2264} A < 224`, `14-16`, `\u{2265} 38`, `8HP`. `from` and `to` are in it,
/// `above` and `below` are not.
pub fn span(text: &str, mark: char, one: impl Fn(&Found) -> Option<f64>) -> Option<Json> {
    let text = clean(text);
    let all = numbers(&text, mark);
    let mut out = Map::new();
    match &all[..] {
        [n] => {
            let (before, after) = (sign(&text[..n.from], false), sign(&text[n.to..], true));
            let v = as_json(one(n)?);
            match before.or(after) {
                Some(end) => {
                    out.insert(end.to_string(), v);
                }
                None => {
                    out.insert("from".to_string(), v.clone());
                    out.insert("to".to_string(), v);
                }
            }
        }
        [a, b] => {
            let between = &text[a.to..b.from];
            // The first sign is of the first number, the last one of the second.
            let signs: Vec<usize> = between
                .char_indices()
                .filter(|(_, c)| {
                    LESS.contains(c)
                        || LESS_OR.contains(c)
                        || MORE.contains(c)
                        || MORE_OR.contains(c)
                })
                .map(|(i, _)| i)
                .collect();
            let (first, second) = match signs[..] {
                [] => (Some("from"), Some("to")),
                [at] => (sign(&between[..=at], true), Some("to")),
                [at, ..] => {
                    let last = signs[signs.len() - 1];
                    let cut = at + between[at..].chars().next().map_or(1, char::len_utf8);
                    (sign(&between[..cut], true), sign(&between[last..], false))
                }
            };
            let (x, y) = (one(a)?, one(b)?);
            if x > y {
                return None;
            }
            out.insert(first?.to_string(), as_json(x));
            out.insert(second?.to_string(), as_json(y));
        }
        _ => return None,
    }
    Some(Json::Object(out))
}

/// The ends of a range as a cell prints them: `-15 ~ 52`, `112 to 448`, `\u{43e}\u{442} 40`, `up to 60`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ends {
    pub min: Option<f64>,
    pub nom: Option<f64>,
    pub max: Option<f64>,
}

/// The words before a number that is an end by itself.
const FROM: [&str; 7] = [
    "from",
    "\u{43e}\u{442}",
    "min",
    "minimum",
    "\u{43c}\u{438}\u{43d}",
    "\u{43d}\u{435} \u{43c}\u{435}\u{43d}\u{435}\u{435}",
    "\u{2265}",
];
const UP_TO: [&str; 9] = [
    "up to",
    "\u{434}\u{43e}",
    "max",
    "maximum",
    "\u{43c}\u{430}\u{43a}\u{441}",
    "\u{43d}\u{435} \u{431}\u{43e}\u{43b}\u{435}\u{435}",
    "\u{2264}",
    "less than",
    "<",
];

/// The ends in `text`; `name` is of its row, which may say which end one number is.
pub fn ends(
    text: &str,
    name: &str,
    mark: char,
    one: impl Fn(&Found) -> Option<f64>,
) -> Option<Ends> {
    let text = clean(text);
    let all = numbers(&text, mark);
    let first = all.first()?;
    let between = |a: &Found, b: &Found| {
        let t = text[a.to..b.from].to_lowercase();
        let t: String = t.chars().filter(|c| !c.is_whitespace()).collect();
        // The unit may stand after the first number as well.
        let dash =
            "-\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}\u{2212}~\u{ff5e}\u{223c}\u{2026}\u{f7}";
        t.contains(|c: char| dash.contains(c))
            || t.contains("to")
            || t.contains("\u{434}\u{43e}")
            || t.contains("...")
            || t.contains('\u{81f3}')
    };
    if let Some(second) = all.get(1).filter(|b| between(first, b)) {
        let (a, b) = (one(first)?, one(second)?);
        return (a <= b).then_some(Ends {
            min: Some(a),
            nom: None,
            max: Some(b),
        });
    }
    let v = Some(one(first)?);
    let low = format!("{} ", text[..first.from].to_lowercase());
    let name = name.to_lowercase();
    let last: Vec<&str> = name.split_whitespace().rev().take(3).collect();
    let last = last.join(" ");
    // A word is known by its beginning: `min` is in `nominal`, and is none of it.
    let said = |all: &[&str], of: &str| {
        let words = || of.split(|c: char| !c.is_alphanumeric());
        let one = |w: &&str| {
            let single = w.chars().all(char::is_alphabetic);
            let long = w.chars().count() > 3;
            match single {
                true => words().any(|o| o == *w || (long && o.starts_with(*w))),
                false => of.contains(*w),
            }
        };
        all.iter().any(one)
    };
    Some(
        if said(&FROM, &low) || (said(&FROM, &last) && !said(&UP_TO, &last)) {
            Ends {
                min: v,
                ..Ends::default()
            }
        } else if said(&UP_TO, &low) || said(&UP_TO, &last) {
            Ends {
                max: v,
                ..Ends::default()
            }
        } else {
            Ends {
                nom: v,
                ..Ends::default()
            }
        },
    )
}

/// The ranges of a cell, each with the words in brackets after it: `50%~200% (Single)`.
pub fn ranges(text: &str, mark: char, one: impl Fn(&Found) -> Option<f64>) -> Option<Json> {
    let text = clean(text);
    let mut out = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let rest = &text[from..];
        let end = rest.find(')').map_or(rest.len(), |i| i + 1);
        let piece = &rest[..end];
        let (cell, when) = match piece.split_once('(') {
            Some((c, w)) => (c, w.trim_end_matches(')').trim()),
            None => (piece, ""),
        };
        if let Some(e) = ends(cell, "", mark, &one) {
            let mut m = Map::new();
            let (min, max) = (e.min, e.max.or(e.nom));
            min.map(|v| m.insert("min".to_string(), as_json(v)));
            max.map(|v| m.insert("max".to_string(), as_json(v)));
            if !when.is_empty() {
                m.insert("when".to_string(), json!(when));
            }
            out.push(Json::Object(m));
        }
        from += end;
    }
    (!out.is_empty()).then_some(Json::Array(out))
}

/// The side a letter of `(W\u{d7}H\u{d7}D)` or a word of a row stands for.
fn side(word: &str) -> Option<char> {
    let w = word.trim().to_lowercase();
    let is = |all: &[&str]| all.contains(&w.as_str());
    if is(&[
        "w",
        "\u{448}",
        "width",
        "\u{448}\u{438}\u{440}\u{438}\u{43d}\u{430}",
        "\u{5bbd}",
        "\u{5bbd}\u{5ea6}",
        "ancho",
    ]) {
        Some('w')
    } else if is(&[
        "h",
        "\u{432}",
        "height",
        "\u{432}\u{44b}\u{441}\u{43e}\u{442}\u{430}",
        "\u{9ad8}",
        "\u{9ad8}\u{5ea6}",
        "alto",
    ]) {
        Some('h')
    } else if is(&[
        "d",
        "\u{433}",
        "depth",
        "\u{433}\u{43b}\u{443}\u{431}\u{438}\u{43d}\u{430}",
        "\u{6df1}",
        "\u{539a}",
        "\u{539a}\u{5ea6}",
        "fondo",
    ]) {
        Some('d')
    } else if is(&[
        "l",
        "\u{434}",
        "length",
        "\u{434}\u{43b}\u{438}\u{43d}\u{430}",
        "\u{957f}",
    ]) {
        Some('l')
    } else {
        None
    }
}

/// The order of the sides in a name: `(W\u{d7}H\u{d7}D)`, `(\u{428}\u{445}\u{412}\u{445}\u{413})`.
fn order(name: &str) -> Option<[char; 3]> {
    let cross = ['x', 'X', '\u{d7}', '\u{445}', '\u{425}', '*'];
    let words = name.split(|c: char| c.is_whitespace() || "(),:".contains(c));
    for w in words {
        let parts: Vec<Option<char>> = w.split(cross).map(side).collect();
        if let [Some(a), Some(b), Some(c)] = parts[..] {
            let all = [a, b, c];
            // A length beside a width and a height is the depth, and beside a depth the width.
            let l = if all.contains(&'w') { 'd' } else { 'w' };
            return Some(all.map(|c| if c == 'l' { l } else { c }));
        }
    }
    None
}

/// The one side the name of a row is of: `Net dimensions Height mm`.
pub fn side_of(name: &str) -> Option<char> {
    let mut of = name.split_whitespace().filter_map(side);
    let one = of.next_back()?;
    (one != 'l').then_some(one)
}

/// Three sides by the order the name tells, and whether it does.
pub fn sizes(
    text: &str,
    name: &str,
    mark: char,
    one: impl Fn(&Found) -> Option<f64>,
) -> Option<([(char, f64); 3], bool)> {
    let text = clean(text);
    let all = numbers(&text, mark);
    let [a, b, c] = all.get(..3)?.try_into().ok()?;
    let v = [one(&a)?, one(&b)?, one(&c)?];
    let told = order(name).or_else(|| order(&text));
    let of = told.unwrap_or(['w', 'h', 'd']);
    Some((
        [(of[0], v[0]), (of[1], v[1]), (of[2], v[2])],
        told.is_some(),
    ))
}

/// Whether `text` is the name of a model: letters with digits in one word, and no unit, no name of
/// a refrigerant, no protection class.
pub fn is_model(text: &str) -> bool {
    let t = clean(text);
    let first = t.split([' ', '/']).next().unwrap_or("");
    let letters = first.chars().filter(|c| c.is_ascii_uppercase()).count();
    let digits = first.chars().filter(char::is_ascii_digit).count();
    let begins = t.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
    let refrigerant = first.len() < 8
        && first.starts_with('R')
        && first[1..]
            .trim_start_matches('-')
            .starts_with(|c: char| c.is_ascii_digit())
        && first[1..].chars().filter(char::is_ascii_alphabetic).count() < 2;
    let class = [
        "IP", "IEC", "EN", "DIN", "GB", "ISO", "G1", "G3", "DN", "PVC", "DB", "WB", "HP",
    ];
    let known = class.iter().any(|c| {
        first
            .strip_prefix(c)
            .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit() || "X-:".contains(c)))
    });
    begins
        && letters >= 1
        && digits >= 1
        && first.chars().count() >= 4
        && !refrigerant
        && !known
        && t.split_whitespace().count() <= 4
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(name: &str) -> &'static Quantity {
        &data().quantities[name]
    }

    fn plain(n: &Found) -> Option<f64> {
        Some(n.v)
    }

    #[test]
    fn a_slope_is_a_part_of_one() {
        for (t, v) in [
            ("at least 1:100 away", 0.01),
            ("above 1/50", 0.02),
            ("min. 1 %", 0.01),
            ("1 in 80", 0.0125),
            ("20 mm/m", 0.02),
            ("a 25 mm pipe, 1:100", 0.01),
        ] {
            assert_eq!(slope(t, '.'), Some(v), "{t}");
        }
        assert_eq!(slope("10 mm", '.'), None);
    }

    #[test]
    fn a_dash_is_a_sign_or_parts_two_numbers() {
        let of = |t: &str| numbers(t, '.').iter().map(|n| n.v).collect::<Vec<f64>>();
        assert_eq!(of("-15 ~ 52"), [-15.0, 52.0]);
        assert_eq!(of("14-16"), [14.0, 16.0]);
        assert_eq!(of("\u{43e}\u{442} -40 \u{434}\u{43e} 50"), [-40.0, 50.0]);
        assert_eq!(of("10 \u{b0}C -43 \u{b0}C"), [10.0, 43.0]);
        assert_eq!(of("MVi-200"), [200.0]);
        assert_eq!(of("-25 ~ 19/-25~27"), [-25.0, 19.0, -25.0, 27.0]);
        assert_eq!(of("\u{3a6}9.53/\u{3a6}15.9"), [9.53, 15.9]);
        assert_eq!(numbers("0,015", ',')[0].v, 0.015);
        assert_eq!(numbers("1,849 mm", '.')[0].v, 1849.0);
    }

    #[test]
    fn a_number_is_of_its_unit_or_of_the_one_told() {
        let of = |quantity: &str, t: &str, told: Option<f64>| {
            let n = numbers(t, '.')[0];
            measured(q(quantity), t, &n, told).map(|m| (m.v, m.changed, m.bare))
        };
        assert_eq!(of("kg", "63 kg", None), Some((63.0, false, false)));
        assert_eq!(of("kw", "14000", Some(0.001)), Some((14.0, true, false)));
        assert_eq!(of("kw", "14", None), Some((14.0, false, true)));
        assert_eq!(of("kw", "1.65 kWh", None), None);
        assert_eq!(of("m", "\u{2264} 175m", None), Some((175.0, false, false)));
        assert_eq!(of("m2", "3.10 m\u{b2}", None), Some((3.1, false, false)));
        assert_eq!(of("hp", "8HP", None), Some((8.0, false, false)));
        assert_eq!(
            unit_in(q("mm"), "Pipe Diameter (mm OD) Liquid pipe"),
            Some(1.0)
        );
        assert_eq!(unit_in(q("index"), "indoor units (\u{d7} 100W)"), Some(1.0));
        assert_eq!(unit_in(q("m3h"), "Air flow rate m\u{b3} /h"), Some(1.0));
        assert!(is_unit("dB (A)") && is_unit("\u{b0}C(DB)") && !is_unit("Capacity"));
    }

    #[test]
    fn a_row_is_for_what_its_first_cell_says() {
        let of = |t: &str| span(t, '.', plain).map_or(String::new(), |v| v.to_string());
        assert_eq!(of("< 168"), r#"{"below":168}"#);
        assert_eq!(of("168 \u{2264} A < 224"), r#"{"below":224,"from":168}"#);
        assert_eq!(of("1040 \u{2264} A"), r#"{"from":1040}"#);
        assert_eq!(of("A < 56"), r#"{"below":56}"#);
        assert_eq!(of("14-16"), r#"{"from":14,"to":16}"#);
        assert_eq!(of("\u{2264} 24"), r#"{"to":24}"#);
        assert_eq!(of("> \u{424}40"), r#"{"above":40}"#);
        assert_eq!(of("\u{424}20 \u{2013} \u{424}40"), r#"{"from":20,"to":40}"#);
        assert_eq!(of("8HP"), r#"{"from":8,"to":8}"#);
        assert_eq!(of("20<A\u{2264}30"), r#"{"above":20,"to":30}"#);
    }

    #[test]
    fn ends_are_two_numbers_or_the_one_that_is_told() {
        let of = |t: &str, name: &str| {
            let e = ends(t, name, '.', plain).unwrap();
            (e.min, e.nom, e.max)
        };
        assert_eq!(of("-15 ~ 52", ""), (Some(-15.0), None, Some(52.0)));
        assert_eq!(
            of("112 to 291.2 (448)", ""),
            (Some(112.0), None, Some(291.2))
        );
        assert_eq!(
            of("1.2", "Water Flow Rate Minimum m\u{b3}/h"),
            (Some(1.2), None, None)
        );
        assert_eq!(
            of("80", "Water Side, Max \u{b0}C"),
            (None, None, Some(80.0))
        );
        assert_eq!(
            of("2.4", "Water Flow Rate Nominal m\u{b3}/h"),
            (None, Some(2.4), None)
        );
        assert_eq!(of("\u{43e}\u{442} 40", ""), (Some(40.0), None, None));
        let r = ranges(
            "50%~200% (Single) 50%~150% (2 units combination)",
            '.',
            plain,
        )
        .unwrap();
        let said = r#"[{"max":200,"min":50,"when":"Single"},{"max":150,"min":50,"when":"2 units combination"}]"#;
        assert_eq!(r.to_string(), said);
    }

    #[test]
    fn sides_are_told_by_the_name() {
        let of = |t: &str, name: &str| sizes(t, name, '.', plain).unwrap();
        let net = "Net dimensions (W\u{d7}H\u{d7}D)";
        assert_eq!(
            of("990\u{d7}1635\u{d7}790", net),
            ([('w', 990.0), ('h', 1635.0), ('d', 790.0)], true)
        );
        let deep = "\u{420}\u{430}\u{437}\u{43c}\u{435}\u{440}\u{44b} (\u{428}\u{445}\u{412}\u{445}\u{413}), \u{43c}\u{43c}";
        assert_eq!(of("218\u{445}286\u{445}86", deep).0[1], ('h', 286.0));
        assert!(!of("1x2x3", "Dimensions").1);
        assert_eq!(side_of("Net Dimensions Height mm"), Some('h'));
        assert_eq!(side_of("Net Dimensions mm"), None);
    }

    #[test]
    fn models_are_told_from_units_and_refrigerants() {
        for m in [
            "MV6-R252WV2RN1",
            "MS01/N1-D\u{b9}",
            "REYQ8U",
            "SMK-D140HHN1-3",
            "WWA150HPI",
        ] {
            assert!(is_model(m), "{m}");
        }
        for m in [
            "R410A",
            "R-134a",
            "IP24",
            "V/N/Hz",
            "8HP",
            "DC inverter",
            "PVC25",
            "DB:22,WB:15",
        ] {
            assert!(!is_model(m), "{m}");
        }
        assert_eq!(clean("MS01/N1-D\u{b9}"), "MS01/N1-D");
        assert_eq!(clean("Air flow m\u{b3} /h\u{b2}"), "Air flow m\u{b3} /h");
        assert_eq!(clean("Air flow rate 3 m 3 /h"), "Air flow rate 3 m3/h");
    }
}
