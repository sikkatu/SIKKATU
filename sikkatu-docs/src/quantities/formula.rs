// SPDX-License-Identifier: AGPL-3.0-or-later
//! Arithmetic written as text: numbers, names, `+`, `-`, `×`, `÷` and brackets, and nothing that
//! could be called. The steps by which a quantity follows from others
//! (`data/quantity_rules.json`) are such texts, so that whoever reads a number can read how it
//! came about.

use std::collections::{BTreeMap, BTreeSet};

/// What a formula is made of.
#[derive(Clone, Debug, PartialEq)]
enum Sum {
    Number(f64),
    Name(String),
    Of(Box<Sum>, char, Box<Sum>),
    Minus(Box<Sum>),
}

/// Why a formula has no value.
#[derive(Clone, Debug, PartialEq)]
pub enum Wrong {
    /// It does not read: the place of the first letter that does not fit, from none.
    At(usize),
    /// Nobody has said what these are.
    Unknown(BTreeSet<String>),
    /// It divides by nothing.
    ByZero,
}

struct Reader<'t> {
    text: &'t [char],
    at: usize,
}

impl Reader<'_> {
    fn next(&mut self) -> Option<char> {
        while self.text.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
        let c = *self.text.get(self.at)?;
        // Each sign in the ways people write it.
        Some(match c {
            '\u{2212}' => '-',
            '\u{d7}' | '\u{b7}' => '*',
            '\u{f7}' | ':' => '/',
            c => c,
        })
    }

    fn sum(&mut self) -> Result<Sum, Wrong> {
        let mut out = self.product()?;
        while let Some(c @ ('+' | '-')) = self.next() {
            self.at += 1;
            out = Sum::Of(Box::new(out), c, Box::new(self.product()?));
        }
        Ok(out)
    }

    fn product(&mut self) -> Result<Sum, Wrong> {
        let mut out = self.one()?;
        while let Some(c @ ('*' | '/')) = self.next() {
            self.at += 1;
            out = Sum::Of(Box::new(out), c, Box::new(self.one()?));
        }
        Ok(out)
    }

    fn one(&mut self) -> Result<Sum, Wrong> {
        match self.next() {
            Some('-') => {
                self.at += 1;
                Ok(Sum::Minus(Box::new(self.one()?)))
            }
            Some('(') => {
                self.at += 1;
                let out = self.sum()?;
                if self.next() != Some(')') {
                    return Err(Wrong::At(self.at));
                }
                self.at += 1;
                Ok(out)
            }
            Some(c) if c.is_ascii_digit() => {
                let from = self.at;
                let word = self.word(|c| c.is_ascii_digit() || c == '.');
                word.parse().map(Sum::Number).map_err(|_| Wrong::At(from))
            }
            Some(c) if c.is_ascii_lowercase() => {
                let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
                Ok(Sum::Name(self.word(fits)))
            }
            _ => Err(Wrong::At(self.at)),
        }
    }

    fn word(&mut self, fits: impl Fn(char) -> bool) -> String {
        let rest = self.text[self.at..].iter();
        let word: String = rest.take_while(|c| fits(**c)).collect();
        self.at += word.chars().count();
        word
    }
}

impl Sum {
    fn names(&self, out: &mut BTreeSet<String>) {
        match self {
            Sum::Number(_) => {}
            Sum::Name(n) => {
                out.insert(n.clone());
            }
            Sum::Of(a, _, b) => {
                a.names(out);
                b.names(out);
            }
            Sum::Minus(a) => a.names(out),
        }
    }

    fn value(&self, known: &BTreeMap<String, f64>) -> Result<f64, Wrong> {
        Ok(match self {
            Sum::Number(v) => *v,
            Sum::Name(n) => known[n],
            Sum::Minus(a) => -a.value(known)?,
            Sum::Of(a, sign, b) => {
                let (a, b) = (a.value(known)?, b.value(known)?);
                match sign {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    _ if b == 0.0 => return Err(Wrong::ByZero),
                    _ => a / b,
                }
            }
        })
    }
}

fn read(text: &str) -> Result<Sum, Wrong> {
    let text: Vec<char> = text.chars().collect();
    let mut r = Reader { text: &text, at: 0 };
    let out = r.sum()?;
    match r.next() {
        None => Ok(out),
        Some(_) => Err(Wrong::At(r.at)),
    }
}

/// The names in a formula.
pub fn names(text: &str) -> Result<BTreeSet<String>, Wrong> {
    let mut out = BTreeSet::new();
    read(text)?.names(&mut out);
    Ok(out)
}

/// What a formula comes to with what is known.
pub fn value(text: &str, known: &BTreeMap<String, f64>) -> Result<f64, Wrong> {
    let of = read(text)?;
    let mut all = BTreeSet::new();
    of.names(&mut all);
    all.retain(|n| !known.contains_key(n));
    if !all.is_empty() {
        return Err(Wrong::Unknown(all));
    }
    of.value(known)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> BTreeMap<String, f64> {
        [("caps_m2", 8.0), ("dig_side_m", 0.5), ("n", 3.0)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect()
    }

    #[test]
    fn formula_parser() {
        let of = |text: &str| value(text, &known());
        for (text, want) in [
            ("1 + 2 \u{d7} 3", 7.0),
            ("(1 + 2) * 3", 9.0),
            ("2 - 3 - 4", -5.0),
            ("12 \u{f7} 3 \u{f7} 2", 2.0),
            ("-2 \u{d7} -(1 + 1)", 4.0),
            (
                "caps_m2 + 4 \u{d7} n \u{d7} dig_side_m \u{d7} dig_side_m",
                11.0,
            ),
            ("0.25", 0.25),
            ("7 \u{2212} 2", 5.0),
        ] {
            assert_eq!(of(text), Ok(want), "{text}");
        }
        // The place of what does not fit.
        for (text, at) in [
            ("", 0),
            ("1 +", 3),
            ("(1 + 2", 6),
            ("1 2", 2),
            ("1 + max(2, 3)", 7),
            ("1.2.3", 0),
            ("2 ^ 3", 2),
            ("Caps", 0),
            ("__import__", 0),
        ] {
            assert_eq!(of(text), Err(Wrong::At(at)), "{text}");
        }
        assert_eq!(of("1 \u{f7} (n - 3)"), Err(Wrong::ByZero));
        let missing = ["bed_m", "swell"].map(String::from).into_iter().collect();
        assert_eq!(
            of("caps_m2 * bed_m * (1 + swell)"),
            Err(Wrong::Unknown(missing))
        );
        // What a name is, a function is not: there is nothing to call.
        assert_eq!(names("n \u{d7} (a - b)").unwrap().len(), 3);
    }
}
