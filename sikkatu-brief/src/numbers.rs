// SPDX-License-Identifier: AGPL-3.0-or-later
//! A number of an answer stands in the user's words (PR 3.12): an area, a length, a share
//! or a sum the model writes must be one of the numbers of its quote or of the question
//! the user answered (`asked`), as said or in another unit (square feet, millimetres,
//! sotkas, thousands), the middle of a range said ("120-150") or the product of two sides
//! ("3 by 4"). A number found nowhere is a number the model made up: the answer goes back
//! to it. Counts and storeys are words more often than digits ("three bedrooms") and are
//! not checked here.

use serde_json::Value;
use sikkatu_llm::Problem;

use crate::fallback::number_word;

/// How many of the measure of the field one unit the user may say is: itself, a
/// hundredth (a percent, centimetres), a thousandth (millimetres), thousands, millions,
/// square feet, feet, sotkas, the Thai ngan, rai and square wa, acres, hectares, the
/// Chinese mu.
const UNITS: [f64; 16] = [
    1.0,
    0.01,
    0.001,
    1_000.0,
    1_000_000.0,
    0.092_903_04,
    0.304_8,
    0.025_4,
    100.0,
    400.0,
    1_600.0,
    4.0,
    4_046.856_422_4,
    10_000.0,
    10_000.0 / 15.0,
    1_000_000_000.0,
];

/// The numbers written in `text`: digits with a decimal comma or point (and the same
/// digits read with the comma as a separator of thousands), digits with spaces between
/// thousands, and numbers in words. A digit right after a letter ("m2") is no number, but
/// one right after a Chinese character or a Thai letter is ("\u{5bbd}20\u{7c73}"); Thai and
/// full-width digits are digits, and Chinese numerals are numbers (PR 3.17).
pub fn numbers_in(text: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let chars: Vec<char> = text
        .chars()
        .map(|c| match c {
            '\u{0e50}'..='\u{0e59}' => char::from(b'0' + (c as u32 - 0x0e50) as u8),
            '\u{ff10}'..='\u{ff19}' => char::from(b'0' + (c as u32 - 0xff10) as u8),
            _ => c,
        })
        .collect();
    let mut i = 0;
    while i < chars.len() {
        // A digit after a letter belongs to a word ("m2", "ft2"), not to a number; after
        // the letter "by" between digits ("18x32") it is a number. Chinese and Thai write
        // no space between a word and a number.
        let by = i >= 2
            && matches!(chars[i - 1], 'x' | 'X' | '\u{0445}' | '\u{0425}')
            && chars[i - 2].is_ascii_digit();
        let word = i > 0 && chars[i - 1].is_alphabetic() && !crate::data::unspaced(chars[i - 1]);
        if !chars[i].is_ascii_digit() || (word && !by) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len()
            && (chars[i].is_ascii_digit()
                || (matches!(chars[i], ',' | '.' | ' ' | '\u{00a0}' | '\u{202f}')
                    && chars.get(i + 1).is_some_and(char::is_ascii_digit)))
        {
            i += 1;
        }
        let raw: String = chars[start..i].iter().collect();
        let plain: String = raw.chars().filter(char::is_ascii_digit).collect();
        if let Ok(n) = plain.parse::<f64>() {
            out.push(n);
        }
        // The last comma or point as a decimal sign; spaces as separators of thousands.
        let cut = raw.rfind([',', '.']);
        if let Some(at) = cut {
            let whole: String = raw[..at].chars().filter(char::is_ascii_digit).collect();
            let frac: String = raw[at + 1..].chars().filter(char::is_ascii_digit).collect();
            if let Ok(n) = format!("{whole}.{frac}").parse::<f64>() {
                out.push(n);
            }
        }
        // Each group alone: "120 150" may be two numbers.
        for part in raw.split([' ', '\u{00a0}', '\u{202f}']) {
            let p = part.replace(',', ".");
            if let Ok(n) = p.parse::<f64>() {
                out.push(n);
            }
        }
    }
    for w in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        if let Some(n) = number_word(w) {
            out.push(n);
        }
    }
    // Chinese numerals inside a run of characters ("\u{4e09}\u{5341}\u{4e07}": thirty, then ten
    // thousand as a unit).
    let mut run = String::new();
    for c in chars.iter().copied().chain(std::iter::once(' ')) {
        if crate::fallback::han_numeral(c) {
            run.push(c);
        } else if !run.is_empty() {
            out.extend(crate::fallback::han_number(&run));
            run.clear();
        }
    }
    out
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.01f64.max(0.005 * b.abs())
}

/// Whether `v` is one of `nums` in some unit, the middle of two, or the product of two.
pub fn stands(v: f64, nums: &[f64]) -> bool {
    let one = |n: f64| UNITS.iter().any(|k| close(v, n * k));
    nums.iter().any(|&n| one(n))
        || nums.iter().enumerate().any(|(i, &a)| {
            nums[i + 1..]
                .iter()
                .any(|&b| one((a + b) / 2.0) || one(a * b))
        })
}

/// The numbers of `answer` (the statements of a reply) that stand neither in their quote
/// nor in `asked`.
pub fn number_problems(answer: &Value, asked: &str) -> Vec<Problem> {
    let mut out = Vec::new();
    let asked_nums = numbers_in(asked);
    let mut check = |pointer: String, v: Option<f64>, quote: &str| {
        let Some(v) = v else {
            return;
        };
        let mut nums = numbers_in(quote);
        nums.extend(&asked_nums);
        if !stands(v, &nums) {
            out.push(Problem::new(
                pointer,
                format!(
                    "the number {v} is neither in its words \u{00ab}{quote}\u{00bb} nor in the \
                     question: write the number the user said, or leave the field out"
                ),
            ));
        }
    };
    let items = |key: &str| -> Vec<(usize, Value)> {
        answer[key]
            .as_array()
            .map(|a| a.iter().cloned().enumerate().collect())
            .unwrap_or_default()
    };
    let quote_of = |it: &Value| it["source"]["quote"].as_str().unwrap_or("").to_string();
    for key in ["total_area_m2", "setback_m", "storey_height_m"] {
        for (i, it) in items(key) {
            check(
                format!("/{key}/{i}/value"),
                it["value"].as_f64(),
                &quote_of(&it),
            );
        }
    }
    let fields: [(&str, &[&str]); 4] = [
        ("plot", &["width_m", "depth_m"]),
        ("footprint", &["max_area_m2", "max_side_m"]),
        ("budget", &["total"]),
        ("roof", &["slope_deg"]),
    ];
    for (key, names) in fields {
        for (i, it) in items(key) {
            for name in names {
                let at = format!("/{key}/{i}/value/{name}");
                check(at, it["value"][*name].as_f64(), &quote_of(&it));
            }
        }
    }
    for (i, it) in items("roof") {
        let more = it["value"]["more"].as_array();
        for (k, m) in more.into_iter().flatten().enumerate() {
            let at = format!("/roof/{i}/value/more/{k}/n");
            check(at, m["n"].as_f64(), &quote_of(&it));
        }
    }
    for (i, it) in items("rooms") {
        let q = quote_of(&it);
        check(format!("/rooms/{i}/area_m2"), it["area_m2"].as_f64(), &q);
        let g = &it["glazing"];
        let gq = g["source"]["quote"].as_str().unwrap_or("").to_string();
        // All of it is a share of one in words ("the whole wall", PR 3.15).
        let whole = g["share"].as_f64() == Some(1.0) && crate::fallback::says_whole(&gq);
        check(
            format!("/rooms/{i}/glazing/share"),
            g["share"].as_f64().filter(|_| !whole),
            &gq,
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_stand_in_their_words() {
        let q = |v: f64, quote: &str| stands(v, &numbers_in(quote));
        assert!(q(25.0, "not less than 25 m2"));
        assert!(q(139.354_56, "1500 sq ft"));
        assert!(q(135.0, "120-150 m2"));
        assert!(q(135.0, "from 120 to 150"));
        assert!(q(12.0, "a kitchen 3 by 4"));
        assert!(q(32.0, "a plot 18x32 m"));
        assert!(q(5_000_000.0, "5 million baht"));
        assert!(q(1_500.0, "1 500 m2"));
        assert!(q(1.5, "1,5 m"));
        assert!(q(0.5, "half of the wall, 50 %"));
        assert!(q(2.0, "two storeys"));
        assert!(!q(40.0, "a large living room"));
        assert!(!q(26.0, "not less than 25"));
        // Chinese and Thai put no space before a number (PR 3.17).
        assert!(q(20.0, "\u{5bbd}20\u{7c73}"));
        assert!(q(30.0, "\u{957f}\u{ff13}\u{ff10}\u{7c73}"));
        assert!(q(300_000.0, "\u{9884}\u{7b97}30\u{4e07}"));
        assert!(q(
            300_000.0,
            "\u{9884}\u{7b97}\u{4e09}\u{5341}\u{4e07}\u{5143}"
        ));
        assert!(q(2.0, "\u{e0a}\u{e31}\u{e49}\u{e19}2"));
        assert!(q(
            20.0,
            "\u{e01}\u{e27}\u{e49}\u{e32}\u{e07} \u{e52}\u{e50} \u{e40}\u{e21}\u{e15}\u{e23}"
        ));
        assert!(!q(2.0, "150 m2"));
        let answer = json!({
            "total_area_m2": [{"value": 500, "source": {"kind": "user", "quote": "about 500"}}],
            "rooms": [
                {"kind": "living", "area_m2": 40, "source": {"kind": "user", "quote": "a large living room"}},
                {"kind": "kitchen", "area_m2": 20, "source": {"kind": "user", "quote": "a kitchen"}}
            ]
        });
        let p: Vec<String> = number_problems(&answer, "How big is the kitchen? 20 m2?")
            .into_iter()
            .map(|p| p.pointer)
            .collect();
        assert_eq!(p, ["/rooms/0/area_m2"]);
    }

    /// Glass over all of a wall said in words is a share of one; big windows are no
    /// share (PR 3.15).
    #[test]
    fn the_whole_wall_is_a_share_of_one() {
        let glass = |share: f64, quote: &str| {
            let answer = json!({"rooms": [{"kind": "living", "source": {"kind": "user", "quote": "x"},
                "glazing": {"share": share, "sides": 1, "source": {"kind": "user", "quote": quote}}}]});
            number_problems(&answer, "").is_empty()
        };
        assert!(glass(1.0, "a window across the whole wall"));
        assert!(glass(1.0, "\u{043e}\u{043a}\u{043d}\u{043e} \u{0432}\u{043e} \u{0432}\u{0441}\u{044e} \u{0441}\u{0442}\u{0435}\u{043d}\u{0443}"));
        assert!(glass(1.0, "as wide as one side of the room"));
        assert!(!glass(1.0, "big windows"));
        assert!(!glass(0.8, "a window across the whole wall"));
    }
}
