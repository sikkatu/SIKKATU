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
    params: BTreeMap<String, Vec<String>>,
    kinds: BTreeMap<String, Vec<String>>,
    installs: BTreeMap<String, Vec<String>>,
    soils: Vec<(SoilKind, Vec<String>)>,
    formulas: BTreeMap<String, Vec<String>>,
}

/// The words of reports.
pub struct Words {
    /// Longest first.
    pub boreholes: Vec<String>,
    pub params: BTreeMap<String, Vec<String>>,
    pub kinds: BTreeMap<String, Vec<String>>,
    pub installs: BTreeMap<String, Vec<String>>,
    /// (word, kind), longest word first.
    pub soils: Vec<(String, SoilKind)>,
    pub formulas: BTreeMap<String, Vec<String>>,
}

/// `data/geology_words.json`.
pub fn words() -> &'static Words {
    static W: OnceLock<Words> = OnceLock::new();
    W.get_or_init(|| {
        let f: WordsFile = serde_json::from_str(GEOLOGY_WORDS)
            .expect("data/geology_words.json: boreholes, params, kinds, installs, soils");
        let mut boreholes: Vec<String> = f.boreholes.iter().map(|w| w.to_lowercase()).collect();
        boreholes.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
        let mut soils: Vec<(String, SoilKind)> = f
            .soils
            .into_iter()
            .flat_map(|(k, ws)| ws.into_iter().map(move |w| (w.to_lowercase(), k)))
            .collect();
        soils.sort_by(|a, b| {
            b.0.chars()
                .count()
                .cmp(&a.0.chars().count())
                .then(a.0.cmp(&b.0))
        });
        Words {
            boreholes,
            params: f.params,
            kinds: f.kinds,
            installs: f.installs,
            soils,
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

/// A unit as it is compared: lower case, no spaces, `²` and `³` as `2` and `3`, no `^`
/// and no dot at the end.
pub fn unit_key(u: &str) -> String {
    let s: String = u
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '^')
        .map(|c| match c {
            '\u{b2}' => '2',
            '\u{b3}' => '3',
            '\u{2019}' | '\u{2032}' => '\'',
            '\u{201d}' | '\u{2033}' => '"',
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .collect();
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

/// Whether `s` says "no value": empty, a dash, or a slash alone.
pub fn absent(s: &str) -> bool {
    let t = s.trim();
    t.is_empty()
        || matches!(
            t,
            "-" | "\u{2013}" | "\u{2014}" | "\u{2012}" | "\u{2212}" | "/" | "n/a" | "N/A" | "nd"
        )
}

/// The number `text` prints, with the report's decimal mark `mark` (`,` or `.`); the
/// other mark and spaces between digits group thousands. `None` for what is not a number
/// (a dash is [`absent`], not a number).
pub fn number(text: &str, mark: char) -> Option<Printed> {
    let t = text.trim().replace('\u{2212}', "-");
    let (sign, body) = match t.strip_prefix('-') {
        Some(rest) => (-1.0, rest.trim_start()),
        None => (1.0, t.strip_prefix('+').unwrap_or(&t).trim_start()),
    };
    let other = if mark == ',' { '.' } else { ',' };
    let mut digits = String::new();
    let mut decimals = 0u32;
    let mut after = false;
    for c in body.chars() {
        match c {
            '0'..='9' => {
                digits.push(c);
                if after {
                    decimals += 1;
                }
            }
            c if c == mark && !after => {
                after = true;
                digits.push('.');
            }
            c if (c == other || c == ' ' || c == '\u{a0}' || c == '\u{202f}') && !after => {}
            _ => return None,
        }
    }
    if digits.is_empty() || digits == "." {
        return None;
    }
    let v: f64 = digits.parse().ok()?;
    Some(Printed {
        v: sign * v,
        decimals,
    })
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

/// The blows of a sample from the printed blows (`3-4-5`, `50/4"`, `27`) and the printed
/// `N` column (`9`, `R`, `>50`), either may be empty.
pub fn spt(blows: &str, n: &str) -> Result<Spt, ValueError> {
    let u = units();
    let mut out = Spt {
        n: None,
        pen_mm: None,
        refusal: false,
        sum_of_last_two: None,
    };
    let b = blows.trim();
    if !absent(b) {
        let parts: Vec<&str> = b.split(['-', '\u{2013}']).map(str::trim).collect();
        if parts.len() == 3 && parts.iter().all(|p| p.parse::<u32>().is_ok()) {
            let v: Vec<u32> = parts.iter().map(|p| p.parse().expect("digits")).collect();
            out.sum_of_last_two = Some(v[1] + v[2]);
            out.n = Some(v[1] + v[2]);
        } else if let Some(last) = parts.last().and_then(|p| over(p)) {
            // `3-50/4"`: the refusal is the last count.
            out.n = Some(last.0);
            out.pen_mm = Some(last.1);
        } else if let Ok(v) = b.parse::<u32>() {
            out.n = Some(v);
        } else if u.refusal_marks.contains(&b.to_lowercase()) {
            out.refusal = true;
        } else {
            return Err(ValueError::Number(b.to_string()));
        }
    }
    let n = n.trim();
    if !absent(n) {
        if let Ok(v) = n.parse::<u32>() {
            out.n = Some(v);
        } else if let Some((blows, pen)) = over(n) {
            out.n = Some(blows);
            out.pen_mm = Some(pen);
        } else if let Some(more) = n.strip_prefix('>').or_else(|| n.strip_prefix('\u{203a}')) {
            // `>50`: a refusal of more blows than counted.
            out.n = Some(
                more.trim()
                    .parse()
                    .map_err(|_| ValueError::Number(n.into()))?,
            );
            out.refusal = out.pen_mm.is_none();
        } else if u.refusal_marks.contains(&n.to_lowercase()) {
            if out.n.is_none() {
                out.n = Some(u.refusal_blows);
            }
            out.refusal = out.pen_mm.is_none();
        } else {
            return Err(ValueError::Number(n.to_string()));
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
    let key: String = rest
        .chars()
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(c, '-' | '\u{2013}' | '\u{2014}' | '.' | '_' | '#' | '№')
        })
        .collect();
    if key.is_empty() {
        low
    } else {
        key
    }
}

/// The kind of soil the name of a layer says, by its longest word in
/// `data/geology_words.json`.
pub fn soil_of(name: &str) -> Option<SoilKind> {
    let low = format!("{} ", name.to_lowercase());
    words()
        .soils
        .iter()
        .find(|(w, _)| low.contains(w.as_str()))
        .map(|(_, k)| *k)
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

    #[test]
    fn numbers_as_printed() {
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
