// SPDX-License-Identifier: AGPL-3.0-or-later
//! The table of a plot in its paper (PR 4.8): the coordinates of its corners, or the sides one
//! after another with their bearings and lengths.
//!
//! Whoever types a table off a paper misreads a digit now and then. The sides have to come
//! back to where they began, and the area has to be the one the paper gives. What is off by
//! less than a surveyor allows himself is shared out along the way (the rule of Bowditch);
//! what is off by more is refused, with the numbers that would explain it if one digit was
//! misread.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sikkatu_model::lang::{list_sep, num2};
use sikkatu_model::Hemisphere;

use super::{area_fits, bearing, long, twice, AreaFits, En, PlotError};

/// A corner by its coordinates in the grid of the paper.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Corner {
    /// Towards the north: `X` of a Russian or Chinese paper, `NORTE` or `Y` of a Mexican
    /// one, `N`.
    pub n: f64,
    /// Towards the east: `Y` of a Russian or Chinese paper, `ESTE` or `X` of a Mexican one,
    /// `E`.
    pub e: f64,
}

/// A side from one corner to the next.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Course {
    /// The bearing as the paper has it: by quarters (`S 25°8'56.8" W`, `NE 45°12'`) or from
    /// the north clockwise (`205.149`, `205°08'57"`).
    pub bearing: String,
    /// The length in `unit`.
    pub length: f64,
}

/// What the lengths and the coordinates of the paper are in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    #[default]
    M,
    /// Feet of 0.3048 m.
    Ft,
    /// Thai wah of 2 m.
    Wah,
}

impl Unit {
    fn metres(self) -> f64 {
        match self {
            Unit::M => 1.0,
            Unit::Ft => 0.3048,
            Unit::Wah => 2.0,
        }
    }
}

/// How far off its area a paper may be, a share of it.
const AREA_OFF: f64 = 0.02;
/// How far the end of the last side may be from the beginning of the first: a share of the
/// way round, and what always passes, metres.
const GAP: f64 = 0.01;
const GAP_M: f64 = 0.3;
/// The most guesses at a misread number.
const GUESSES: usize = 3;

/// The norths of the band `S`, 32 to 40 degrees north, metres; the same metres of the south
/// are 50 to 58 degrees south, where only the zones 18 to 21 have land.
const BAND_S: std::ops::RangeInclusive<f64> = 3_500_000.0..=4_450_000.0;
const LAND_SO_FAR_SOUTH: std::ops::RangeInclusive<u8> = 18..=21;

/// `47N`, `18S`, `47`: a zone of UTM and its hemisphere. The letter of a band (`14Q`, `17P`)
/// tells the hemisphere as well. `S` is the south, but where the corners `ring` would lie in
/// the ocean then it is the band: `30S` is Andalusia, `51S` is Shandong.
pub fn zone(text: &str, ring: &[En]) -> Result<(u8, Hemisphere), PlotError> {
    let bad = || PlotError::new("plot-zone", &[("zone", text.trim().to_string())]);
    let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let digits = t.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let number: u8 = digits.parse().map_err(|_| bad())?;
    let band = !LAND_SO_FAR_SOUTH.contains(&number)
        && !ring.is_empty()
        && ring.iter().all(|q| BAND_S.contains(&q.1));
    let south = match t[digits.len()..].to_ascii_uppercase().as_str() {
        "" => false,
        one if one.len() == 1 => match one.as_bytes()[0] {
            b'S' => !band,
            b'C'..=b'H' | b'J'..=b'M' => true,
            b'N' | b'P'..=b'R' | b'T'..=b'X' => false,
            _ => return Err(bad()),
        },
        _ => return Err(bad()),
    };
    if !(1..=60).contains(&number) {
        return Err(bad());
    }
    let side = if south { Hemisphere::S } else { Hemisphere::N };
    Ok((number, side))
}

/// The bearing of a text, degrees clockwise from north. The letters may be English, Russian
/// or Chinese, and `O` is the west of a Spanish paper.
pub fn degrees(text: &str) -> Option<f64> {
    let mut quarter = String::new();
    let mut numbers: Vec<String> = Vec::new();
    let mut open = false;
    for c in text.to_uppercase().chars() {
        let digit = c.is_ascii_digit() || (open && (c == '.' || c == ','));
        if digit {
            if !open {
                numbers.push(String::new());
            }
            let last = numbers.last_mut()?;
            last.push(if c == ',' { '.' } else { c });
        }
        open = digit;
        let side = match c {
            'N' | '\u{421}' | '\u{5317}' => 'N',
            'S' | '\u{42e}' | '\u{5357}' => 'S',
            'E' | '\u{412}' | '\u{4e1c}' => 'E',
            'W' | 'O' | '\u{417}' | '\u{897f}' => 'W',
            // Between two sides of the horizon, and the marks of an angle.
            '\u{504f}' | ' ' | '\u{a0}' | '\u{202f}' | ':' | '-' | '\u{b0}' | '\u{ba}' | '\''
            | '"' | '\u{2032}' | '\u{2033}' | '\u{2018}' | '\u{2019}' | '\u{201c}' | '\u{201d}'
            | '`' | '\u{b4}' => continue,
            _ if digit => continue,
            _ => return None,
        };
        quarter.push(side);
    }
    let numbers: Vec<f64> = numbers
        .iter()
        .map(|n| n.trim_end_matches('.').parse().ok())
        .collect::<Option<_>>()?;
    let angle = match numbers.as_slice() {
        [] => None,
        [d] => Some(*d),
        [d, m] if *m < 60.0 => Some(d + m / 60.0),
        [d, m, s] if *m < 60.0 && *s < 60.0 => Some(d + m / 60.0 + s / 3600.0),
        _ => return None,
    };
    let within = |a: f64, most: f64| (0.0..=most).contains(&a).then_some(a);
    match (quarter.as_str(), angle) {
        ("", Some(a)) => within(a, 360.0),
        ("N", None) => Some(0.0),
        ("E", None) => Some(90.0),
        ("S", None) => Some(180.0),
        ("W", None) => Some(270.0),
        ("NE", Some(a)) => within(a, 90.0),
        ("SE", Some(a)) => within(a, 90.0).map(|a| 180.0 - a),
        ("SW", Some(a)) => within(a, 90.0).map(|a| 180.0 + a),
        ("NW", Some(a)) => within(a, 90.0).map(|a| 360.0 - a),
        _ => None,
    }
}

/// A ring from a paper, metres east and north, and how far its sides missed their beginning.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub ring: Vec<En>,
    pub gap_m: Option<f64>,
}

/// The ring of corners.
pub fn of_corners(corners: &[Corner], unit: Unit) -> Table {
    let k = unit.metres();
    Table {
        ring: corners.iter().map(|c| (c.e * k, c.n * k)).collect(),
        gap_m: None,
    }
}

/// The ring of sides walked one after another.
pub fn of_sides(sides: &[Course], unit: Unit) -> Result<Table, PlotError> {
    let k = unit.metres();
    let mut at = (0.0, 0.0);
    let mut ring = vec![at];
    let mut way = vec![0.0];
    let mut dirs = Vec::new();
    for (i, s) in sides.iter().enumerate() {
        let Some(deg) = degrees(&s.bearing) else {
            let vars = [("n", (i + 1).to_string()), ("text", s.bearing.clone())];
            return Err(PlotError::new("plot-bearing", &vars));
        };
        // Clockwise from north: the direction `-deg` counter-clockwise from it.
        let (x, y) = sikkatu_geom::from_north(-deg);
        dirs.push((x, y));
        at = (at.0 + s.length * k * x, at.1 + s.length * k * y);
        ring.push(at);
        way.push(way[i] + s.length * k);
    }
    let all = way.last().copied().unwrap_or(0.0);
    let gap = long((0.0, 0.0), at);
    if gap > (all * GAP).max(GAP_M) {
        // One length misread moves the end along that side.
        let guess = sides
            .iter()
            .zip(&dirs)
            .enumerate()
            .filter_map(|(i, (s, d))| {
                let more = -(at.0 * d.0 + at.1 * d.1);
                let rest = long((-at.0, -at.1), (more * d.0, more * d.1));
                let length = s.length + more / k;
                let good = rest <= (all * GAP / 5.0).max(GAP_M / 3.0) && length > 0.0;
                good.then(|| format!("{}: {} \u{2192} {}", i + 1, num2(s.length), num2(length)))
            });
        let guess: Vec<String> = guess.take(GUESSES).collect();
        let vars = [
            ("gap", num2(gap / k)),
            ("back", num2(bearing(at, (0.0, 0.0)))),
            ("guess", guess.join(list_sep())),
        ];
        let reason = if guess.is_empty() {
            "plot-open"
        } else {
            "plot-open-guess"
        };
        return Err(PlotError::new(reason, &vars));
    }
    ring.pop();
    let share = |i: usize| if all > 0.0 { way[i] / all } else { 0.0 };
    let ring = ring.iter().enumerate();
    let ring = ring.map(|(i, q)| (q.0 - at.0 * share(i), q.1 - at.1 * share(i)));
    Ok(Table {
        ring: ring.collect(),
        gap_m: Some(gap),
    })
}

/// Refuses a ring whose area is not the one of the paper; `corners` are those it was made of,
/// to look for a digit misread.
pub fn check_area(
    ring: &[En],
    said_m2: f64,
    corners: &[Corner],
    unit: Unit,
) -> Result<(), PlotError> {
    let got = twice(ring).abs() / 2.0;
    if area_fits(got, said_m2, AREA_OFF, AREA_OFF) == AreaFits::Yes {
        return Ok(());
    }
    let guess = misread(corners, said_m2, unit);
    let vars = [
        ("got", super::tenth(got)),
        ("said", super::tenth(said_m2)),
        ("guess", guess.join(list_sep())),
    ];
    let reason = if guess.is_empty() {
        "plot-area"
    } else {
        "plot-area-guess"
    };
    Err(PlotError::new(reason, &vars))
}

/// The numbers of the table that give the area of the paper once one digit of one of them is
/// another: the nearest first.
fn misread(corners: &[Corner], said_m2: f64, unit: Unit) -> Vec<String> {
    let k = unit.metres();
    let n = corners.len();
    if n < 3 {
        return Vec::new();
    }
    let area = |c: &[Corner]| twice(&of_corners(c, unit).ring) / 2.0;
    let now = area(corners);
    let want = if now < 0.0 { -said_m2 } else { said_m2 };
    let mut out: Vec<(f64, String)> = Vec::new();
    for i in 0..n {
        let (before, after) = (corners[(i + n - 1) % n], corners[(i + 1) % n]);
        // The area goes with a coordinate by half the distance of the corners beside it.
        let by_n = (before.e - after.e) / 2.0 * k * k;
        let by_e = (after.n - before.n) / 2.0 * k * k;
        for (axis, by) in [("n", by_n), ("e", by_e)] {
            if by.abs() < 0.1 {
                continue;
            }
            let was = if axis == "n" {
                corners[i].n
            } else {
                corners[i].e
            };
            let Some(now) = one_digit(was, (want - now) / by) else {
                continue;
            };
            let mut c = corners.to_vec();
            let at = if axis == "n" {
                &mut c[i].n
            } else {
                &mut c[i].e
            };
            *at = now;
            let off = (area(&c).abs() - said_m2).abs();
            if off <= (said_m2 * 0.002).max(1.0) {
                let text = format!("{}, {axis}: {} \u{2192} {}", i + 1, num2(was), num2(now));
                out.push((off, text));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().take(GUESSES).map(|g| g.1).collect()
}

/// `v` with one digit changed so that it goes about `by` away; hundredths are its last digits.
fn one_digit(v: f64, by: f64) -> Option<f64> {
    let cents = (v.abs() * 100.0).round() as i64;
    let step = (by * 100.0 * v.signum()).round() as i64;
    let mut place = 1i64;
    while place <= step.abs().saturating_mul(2) {
        let digit = cents / place % 10;
        // The digit that comes nearest.
        let d = (step as f64 / place as f64).round() as i64;
        if d != 0 && (0..=9).contains(&(digit + d)) && cents + d * place >= 0 {
            let near = (step - d * place).abs() * 10 <= step.abs();
            if near {
                return Some((cents + d * place) as f64 / 100.0 * v.signum());
            }
        }
        place = place.checked_mul(10)?;
    }
    None
}
