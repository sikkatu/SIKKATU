// SPDX-License-Identifier: AGPL-3.0-or-later
//! How deep the things of a borehole lie, in whatever way its report says it (PR 6.9).
//!
//! The program wants depths under the ground. How they are printed is a custom of the country:
//!
//! * a level over the sea instead of a depth (`-3,80 m NAP`, `+4.20 mPD`, the ground water of
//!   Chinese reports): the depth is the level of the ground less that one. Such a value begins
//!   with [`LEVEL`]: the program puts it there by the heading of the column, and the model
//!   where it reads a page itself. What the rows tell goes before what was said of them: depths
//!   grow down a borehole, and levels do not;
//! * the bottom of a layer alone, with its thickness or without (Russia, China): its top is
//!   the bottom of the layer over it;
//! * the thickness alone: the layers stand on one another, down from the ground.
//!
//! The lines of both readings are put right by the same rules ([`settled`]) before they are
//! compared. The numbers stay those that are printed.
//!
//! The samples of a borehole come from its log and from the tables of the laboratory, which may
//! have been given another piece of the same metre: [`in_order`] puts them one under another.

use std::collections::{BTreeMap, BTreeSet};

use sikkatu_model::{Mm, Sample};

use crate::geology_data::{absent, borehole_key, convert, factor};
use crate::geology_read::{Answer, LogLayerLine, LogLine};

/// What a level over the sea in the place of a depth begins with.
pub(crate) const LEVEL: &str = "elevation ";

/// No borehole for a house goes deeper than this, mm, and its water does not stand higher over
/// the ground.
const DEEPEST: f64 = 200_000.0;
const OVER: f64 = 1_000.0;
/// So much of the ground may be gone before the first layer of a table begins, mm.
const GONE: f64 = 10_000.0;
/// Two depths nearer than this are one, mm.
const SAME: f64 = 1.5;

/// The level that `text` gives in the place of a depth, when it does.
pub(crate) fn level_in(text: &str) -> Option<&str> {
    let t = text.trim();
    let head = t.get(..LEVEL.len())?;
    let is = head.eq_ignore_ascii_case(LEVEL);
    is.then(|| t[LEVEL.len()..].trim())
}

/// `text` without the word that says that it is a level.
pub(crate) fn unnamed(text: &str) -> &str {
    level_in(text).unwrap_or(text)
}

fn named(text: &str) -> String {
    match absent(text) || level_in(text).is_some() {
        true => text.to_string(),
        false => format!("{LEVEL}{}", text.trim()),
    }
}

/// The length `text` in `unit`, a level or a depth, mm.
fn mm(text: &str, unit: &str, mark: char) -> Option<f64> {
    let got = convert("length", unnamed(text), unit, "mm", 0, mark);
    let got = got.ok().flatten().map(|v| v.v);
    got.filter(|v| v.abs() <= HIGHEST_MM)
}

/// No place on earth is higher over the sea, mm, and no borehole for a house is as deep.
pub(crate) const HIGHEST_MM: f64 = 9_000_000.0;

/// How deep `text` is, mm, where the ground is at the level `from`.
pub(crate) fn depth_in(text: &str, unit: &str, from: Option<f64>, mark: char) -> Option<f64> {
    let v = mm(text, unit, mark)?;
    match level_in(text) {
        Some(_) => Some(from? - v),
        None => Some(v),
    }
}

/// The depth `v`, mm, as a report with the decimal mark `mark` would print it in `unit`.
fn printed(v: f64, unit: &str, mark: char) -> String {
    let scale = factor("length", unit).map_or(1_000.0, |(_, f)| f);
    let text = format!("{:.3}", v / scale);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    text.replace('.', &mark.to_string())
}

/// What the lines of both readings tell of a borehole as a whole.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Hole {
    /// The level of the ground, mm, as it is printed.
    ground: Option<f64>,
    /// That from which the levels of its layers count down.
    from: Option<f64>,
    /// How deep it goes, mm.
    end: Option<f64>,
    by_levels: bool,
    /// The lowest bottom of its layers, as it is printed, mm.
    lowest: Option<f64>,
}

impl Hole {
    /// The level of the ground: as it is printed, or where the first layer begins.
    pub(crate) fn ground(&self) -> Option<f64> {
        self.ground.or(self.from)
    }

    /// The level that is nought for the depths of its layers and samples.
    pub(crate) fn from(&self) -> Option<f64> {
        self.from.or(self.ground)
    }
}

/// The boreholes of a report by their keys.
pub(crate) type Holes = BTreeMap<String, Hole>;

/// The boreholes that `answers` tell of.
fn holes(answers: &[&Answer]) -> Holes {
    let mut out = Holes::new();
    for a in answers {
        let mark = a.reading.decimal_mark.char();
        for l in &a.reading.logs {
            let hole = out.entry(borehole_key(&l.borehole)).or_default();
            hole.ground = hole.ground.or(mm(&l.ground, &l.unit, mark));
        }
    }
    // How many layers of a borehole go down as depths do and as levels do, and what is said.
    let mut order: BTreeMap<String, (usize, usize, bool)> = BTreeMap::new();
    let mut highest: BTreeMap<String, f64> = BTreeMap::new();
    for a in answers {
        let mark = a.reading.decimal_mark.char();
        for l in &a.reading.log_layers {
            let key = borehole_key(&l.borehole);
            let hole = out.entry(key.clone()).or_default();
            let (top, bottom) = (mm(&l.top, &l.unit, mark), mm(&l.bottom, &l.unit, mark));
            let (deeper, higher, said) = order.entry(key.clone()).or_default();
            if let Some((t, b)) = top.zip(bottom) {
                *deeper += usize::from(b > t + SAME);
                *higher += usize::from(b < t - SAME);
            }
            *said |= [&l.top, &l.bottom].iter().any(|t| level_in(t).is_some());
            hole.lowest = match (hole.lowest, bottom) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            let thickness = mm(&l.thickness, &l.unit, mark);
            let begins = top.or(bottom.zip(thickness).map(|(b, t)| b + t));
            if let Some(v) = begins {
                let of = highest.entry(key).or_insert(v);
                *of = of.max(v);
            }
        }
    }
    for (key, (deeper, higher, said)) in order {
        let hole = out.entry(key.clone()).or_default();
        hole.by_levels = higher > deeper || (higher == deeper && said);
        if hole.by_levels {
            // The first layer begins at the ground, unless its row is missing. A table may
            // count its levels from the ground itself, whatever that is over the sea.
            let first = highest.get(&key).copied();
            let near = |g: &f64| first.is_none_or(|f| (-SAME..=GONE).contains(&(g - f)));
            hole.from = hole.ground.filter(near).or(first);
        }
    }
    for a in answers {
        let mark = a.reading.decimal_mark.char();
        for l in &a.reading.logs {
            let key = borehole_key(&l.borehole);
            let hole = out.entry(key).or_default();
            let end = mm(&l.end, &l.unit, mark).map(|v| match ends_at_a_level(l, v, hole) {
                true => hole.ground().unwrap_or(0.0) - v,
                false => v.abs(),
            });
            hole.end = hole.end.or(end.filter(|v| (SAME..=DEEPEST).contains(v)));
        }
    }
    out
}

/// Whether the end `v` of a borehole is a level.
fn ends_at_a_level(l: &LogLine, v: f64, hole: &Hole) -> bool {
    let lowest = hole.lowest.filter(|_| hole.by_levels);
    let said = level_in(&l.end).is_some() || lowest.is_some_and(|b| (b - v).abs() <= SAME);
    is_level(v, said, hole.ground(), DEEPEST)
}

/// Whether `v` is a level and no depth where the ground is at `ground` and nothing is deeper
/// than `floor`: as it is `said`, unless that cannot be and the other can.
fn is_level(v: f64, said: bool, ground: Option<f64>, floor: f64) -> bool {
    let as_level = ground.is_some_and(|g| (-OVER..=floor).contains(&(g - v)));
    let as_depth = v.abs() <= floor + SAME;
    match said {
        true => as_level || ground.is_none() || !as_depth,
        false => as_level && !as_depth,
    }
}

/// The lines of the two readings with every depth said in one way: a level begins with
/// [`LEVEL`], and nothing else does; a layer has its top and its bottom, as far as the report tells
/// them. And what is known of each borehole.
pub(crate) fn settled(readings: [Vec<Answer>; 2]) -> ([Vec<Answer>; 2], Holes) {
    let all: Vec<&Answer> = readings.iter().flatten().collect();
    let holes = holes(&all);
    let readings = readings.map(|mut answers| {
        for a in &mut answers {
            by_one_word(a, &holes);
        }
        complete(&mut answers, &holes);
        answers
    });
    (readings, holes)
}

/// Says of every depth of an answer whether it is a level.
fn by_one_word(a: &mut Answer, holes: &Holes) {
    let mark = a.reading.decimal_mark.char();
    let none = Hole::default();
    let of = |borehole: &str| holes.get(&borehole_key(borehole)).unwrap_or(&none);
    let put = |text: &mut String, level: bool| {
        *text = match level {
            true => named(text),
            false => unnamed(text).to_string(),
        };
    };
    for l in &mut a.reading.logs {
        let hole = of(&l.borehole);
        l.ground = unnamed(&l.ground).to_string();
        if let Some(v) = mm(&l.end, &l.unit, mark) {
            let level = ends_at_a_level(l, v, hole);
            put(&mut l.end, level);
        }
        if let Some(v) = mm(&l.water, &l.unit, mark) {
            let floor = hole.end.unwrap_or(DEEPEST);
            let said = level_in(&l.water).is_some();
            put(&mut l.water, is_level(v, said, hole.ground(), floor));
        }
    }
    for l in &mut a.reading.log_layers {
        let level = of(&l.borehole).by_levels;
        put(&mut l.top, level);
        put(&mut l.bottom, level);
    }
    // Two depths of a row go down, and two levels do not.
    let two = |from: &mut String, to: &mut String, unit: &str, hole: &Hole| {
        let Some(v) = mm(from, unit, mark) else {
            return;
        };
        let level = match mm(to, unit, mark) {
            Some(to) if (to - v).abs() > SAME => to < v,
            _ => is_level(v, level_in(from).is_some(), hole.from(), DEEPEST),
        };
        put(from, level);
        put(to, level);
    };
    for l in &mut a.reading.samples {
        two(&mut l.from, &mut l.to, &l.unit, of(&l.borehole));
    }
    for l in &mut a.reading.pile_friction {
        two(&mut l.from, &mut l.to, &l.unit, of(&l.borehole));
    }
    let one = |text: &mut String, unit: &str, hole: &Hole| {
        if let Some(v) = mm(text, unit, mark) {
            let level = is_level(v, level_in(text).is_some(), hole.from(), DEEPEST);
            put(text, level);
        }
    };
    for l in &mut a.reading.pile_tables {
        one(&mut l.friction_from, &l.unit, of(&l.borehole));
    }
    for l in &mut a.reading.pile_tips {
        one(&mut l.tip, &l.unit, of(&l.borehole));
    }
    for l in &mut a.reading.pile_rows {
        one(&mut l.tip, &l.tip_unit, of(&l.borehole));
    }
    for l in &mut a.reading.pressures {
        one(&mut l.depth, &l.depth_unit, of(&l.borehole));
    }
    for l in &mut a.reading.cohesions {
        one(&mut l.depth, &l.depth_unit, of(&l.borehole));
    }
}

/// Gives the layers of each borehole the tops and the bottoms that follow from those of the
/// others.
fn complete(answers: &mut [Answer], holes: &Holes) {
    let mut of_hole: BTreeMap<String, Vec<(&mut LogLayerLine, char)>> = BTreeMap::new();
    for a in answers {
        let mark = a.reading.decimal_mark.char();
        for l in &mut a.reading.log_layers {
            let key = borehole_key(&l.borehole);
            of_hole.entry(key).or_default().push((l, mark));
        }
    }
    let none = Hole::default();
    for (key, mut layers) in of_hole {
        let hole = holes.get(&key).unwrap_or(&none);
        // What is not reached is said in words, or not at all.
        let left_out = |text: &str| absent(text) || !text.contains(char::is_numeric);
        let bare = |l: &LogLayerLine| left_out(&l.top) && left_out(&l.bottom);
        if layers.iter().all(|(l, _)| bare(l) && !absent(&l.thickness)) {
            let mut down = 0.0;
            // A row that was read twice is one layer.
            let mut seen: Vec<(LogLayerLine, [String; 2])> = Vec::new();
            for (l, mark) in &mut layers {
                let known = seen.iter().find(|(o, _)| o == *l);
                if let Some((_, [top, bottom])) = known {
                    (l.top, l.bottom) = (top.clone(), bottom.clone());
                    continue;
                }
                let Some(t) = mm(&l.thickness, &l.unit, *mark) else {
                    break;
                };
                let own = l.clone();
                l.top = printed(down, &l.unit, *mark);
                down += t;
                l.bottom = printed(down, &l.unit, *mark);
                seen.push((own, [l.top.clone(), l.bottom.clone()]));
            }
            continue;
        }
        let depth = |text: &str, unit: &str, mark: char| depth_in(text, unit, hole.from(), mark);
        // Every border of a layer: how deep it is, and how it is printed.
        type Border = (f64, String, String);
        let borders = |of: fn(&LogLayerLine) -> &String| -> Vec<Border> {
            let one = |(l, mark): &(&mut LogLayerLine, char)| {
                let v = depth(of(l), &l.unit, *mark)?;
                Some((v, of(l).clone(), l.unit.clone()))
            };
            layers.iter().filter_map(one).collect()
        };
        let (tops, bottoms) = (borders(|l| &l.top), borders(|l| &l.bottom));
        let as_said = |(v, text, unit): &Border, own: &str, mark: char| match unit == own {
            true => text.clone(),
            false => printed(*v, own, mark),
        };
        for (l, mark) in &mut layers {
            let (top, bottom) = (
                depth(&l.top, &l.unit, *mark),
                depth(&l.bottom, &l.unit, *mark),
            );
            if let Some(b) = bottom.filter(|_| left_out(&l.top)) {
                let over = bottoms.iter().filter(|(v, _, _)| *v < b - SAME);
                let over = over.max_by(|a, b| a.0.total_cmp(&b.0));
                l.top = over.map_or("0".to_string(), |o| as_said(o, &l.unit, *mark));
            }
            if let Some(t) = top.filter(|_| left_out(&l.bottom)) {
                let thickness = mm(&l.thickness, &l.unit, *mark);
                let under = tops.iter().filter(|(v, _, _)| *v > t + SAME);
                let under = under.min_by(|a, b| a.0.total_cmp(&b.0));
                let end = hole.end.filter(|e| *e > t + SAME);
                l.bottom = match (thickness, under) {
                    (Some(d), _) => printed(t + d, &l.unit, *mark),
                    (None, Some(u)) => as_said(u, &l.unit, *mark),
                    (None, None) => end.map_or(String::new(), |e| printed(e, &l.unit, *mark)),
                };
            }
        }
    }
}

/// The layers that some borehole goes through more than once, each with the key of that
/// borehole. Two lines about the same piece of the ground are one layer.
pub(crate) fn twice<'a>(
    answers: impl Iterator<Item = &'a Answer>,
    holes: &Holes,
) -> BTreeSet<(String, String)> {
    let mut seen: BTreeMap<(String, String), Vec<(f64, f64)>> = BTreeMap::new();
    let mut out = BTreeSet::new();
    for a in answers {
        let mark = a.reading.decimal_mark.char();
        for l in &a.reading.log_layers {
            let key = borehole_key(&l.borehole);
            let from = holes.get(&key).and_then(Hole::from);
            let depth = |text: &str| depth_in(text, &l.unit, from, mark);
            let Some((top, bottom)) = depth(&l.top).zip(depth(&l.bottom)) else {
                continue;
            };
            let of = (key, crate::geology_read::layer_key(&l.layer));
            let own = seen.entry(of.clone()).or_default();
            let apart = |(a, b): &(f64, f64)| bottom <= a + SAME || top >= b - SAME;
            if own.iter().any(apart) {
                out.insert(of);
            }
            own.push((top, bottom));
        }
    }
    out
}

// ---------------------------------------------------------------- samples

/// A sample as its line has it.
pub(crate) struct Found<T> {
    /// What it is read from.
    pub of: T,
    pub sample: Sample,
    /// Whether one depth is printed and its end is taken by a rule.
    pub one_depth: bool,
    /// Whether its depth is read off the scale of a log.
    pub by_scale: bool,
}

/// How far a depth read off the scale of a log may be from the printed one, mm.
const OFF: i64 = 310;

/// Whether a sample has its blows.
fn is_driven(s: &Sample) -> bool {
    s.n.is_some() || s.refusal
}

/// Whether the two samples can be one: neither says something the other says otherwise.
fn is_one(a: &Sample, b: &Sample) -> bool {
    let words = |a: &Option<String>, b: &Option<String>| {
        a.as_ref().zip(b.as_ref()).is_none_or(|(a, b)| a == b)
    };
    let real = |of: fn(&Sample) -> Option<f64>| of(a).zip(of(b)).is_none_or(|(a, b)| a == b);
    let blows = |s: &Sample| (s.n, s.refusal);
    words(&a.uscs, &b.uscs)
        && (!is_driven(a) || !is_driven(b) || blows(a) == blows(b))
        && real(|s| s.w_pct.map(|v| v.0))
        && real(|s| s.ll_pct.map(|v| v.0))
        && real(|s| s.pl_pct.map(|v| v.0))
        && real(|s| s.gamma_kn_m3.map(|v| v.0))
        && real(|s| s.uc_pocket_kpa.map(|v| v.0))
        && real(|s| s.qu_kpa.map(|v| v.0))
}

/// The samples of a borehole from the top down, each with what it was read from; then those
/// that were cut at the beginning of the next one, with the end the report prints.
pub(crate) type InOrder<T> = (Vec<(T, Sample)>, Vec<(T, Mm)>);

/// The samples of a borehole one under another, as the model of a project has them: none
/// begins before the one over it ends. A test whose depth is read off the scale of its log is
/// of the sample that a table prints at nearly that depth, when the two can be one.
pub(crate) fn in_order<T: Copy>(all: Vec<Found<T>>) -> InOrder<T> {
    let (off, mut out): (Vec<Found<T>>, Vec<Found<T>>) = all.into_iter().partition(|f| f.by_scale);
    let mut left = Vec::new();
    for f in off {
        let at = f.sample.from_mm.0;
        let away = |o: &Found<T>| {
            let to = if o.one_depth {
                o.sample.from_mm.0
            } else {
                o.sample.to_mm.0
            };
            (o.sample.from_mm.0 - at).max(at - to).max(0)
        };
        let near = out.iter_mut().filter(|o| !o.by_scale && away(o) <= OFF);
        let own = near
            .filter(|o| is_one(&o.sample, &f.sample))
            .min_by_key(|o| away(o));
        let Some(own) = own else {
            left.push(f);
            continue;
        };
        let (s, o) = (f.sample, &mut own.sample);
        if !is_driven(o) && is_driven(&s) {
            (o.n, o.pen_mm, o.refusal) = (s.n, s.pen_mm, s.refusal);
            (o.method, o.src) = (s.method, s.src);
        }
        o.uscs = o.uscs.take().or(s.uscs);
        o.w_pct = o.w_pct.or(s.w_pct);
        o.ll_pct = o.ll_pct.or(s.ll_pct);
        o.pl_pct = o.pl_pct.or(s.pl_pct);
        o.gamma_kn_m3 = o.gamma_kn_m3.or(s.gamma_kn_m3);
        o.uc_pocket_kpa = o.uc_pocket_kpa.or(s.uc_pocket_kpa);
        o.qu_kpa = o.qu_kpa.or(s.qu_kpa);
    }
    out.extend(left);
    out.sort_by_key(|f| f.sample.from_mm.0);
    let mut cut = Vec::new();
    for i in 1..out.len() {
        let next = out[i].sample.from_mm;
        let f = &mut out[i - 1];
        if f.sample.to_mm.0 > next.0 && next.0 > f.sample.from_mm.0 {
            if !f.one_depth {
                cut.push((f.of, f.sample.to_mm));
            }
            f.sample.to_mm = next;
        }
    }
    (out.into_iter().map(|f| (f.of, f.sample)).collect(), cut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    use crate::geology_ask::Part;

    /// An answer about page 1 with these sections; a line needs no page and no quote here.
    fn answer(mark: &str, sections: Value) -> Answer {
        let mut v = json!({"decimal_mark": mark});
        for (name, lines) in sections.as_object().unwrap() {
            let mut lines = lines.clone();
            for l in lines.as_array_mut().unwrap() {
                l["page"] = 1.into();
                l["quote"] = "".into();
            }
            v[name] = lines;
        }
        let part = Part::text(vec![1]);
        let reading = serde_json::from_value(v).unwrap();
        Answer { part, reading }
    }

    fn one(a: Answer) -> (Answer, Holes) {
        let ([mut first, _], holes) = settled([vec![a], Vec::new()]);
        (first.remove(0), holes)
    }

    /// The layers of an answer: tops and bottoms.
    fn borders(a: &Answer) -> Vec<(String, String)> {
        let of = |l: &LogLayerLine| (l.top.clone(), l.bottom.clone());
        a.reading.log_layers.iter().map(of).collect()
    }

    fn pairs(of: &[(&str, &str)]) -> Vec<(String, String)> {
        let own = |(a, b): &(&str, &str)| (a.to_string(), b.to_string());
        of.iter().map(own).collect()
    }

    /// Russia: the bottom and the thickness, in any order, and layers on two pages.
    #[test]
    fn a_layer_begins_where_the_one_over_it_ends() {
        let layers = |of: Value| answer(",", json!({"log_layers": of}));
        let page = layers(json!([
            {"borehole": "1", "layer": "2", "bottom": "3,40", "thickness": "2,60", "unit": "m"},
            {"borehole": "1", "layer": "1", "bottom": "0,80", "thickness": "0,80", "unit": "m"},
            {"borehole": "2", "layer": "1", "bottom": "1,10", "unit": "m"}
        ]));
        let next = layers(json!([
            {"borehole": "1", "layer": "3", "bottom": "800", "unit": "cm"},
            {"borehole": "2", "layer": "3", "top": "1,10", "thickness": "6,9", "unit": "m"}
        ]));
        let ([of, _], _) = settled([vec![page, next], Vec::new()]);
        let first = pairs(&[("0,80", "3,40"), ("0", "0,80"), ("0", "1,10")]);
        assert_eq!(borders(&of[0]), first);
        assert_eq!(borders(&of[1]), pairs(&[("340", "800"), ("1,10", "8")]));
        // The thickness alone.
        let bare = json!([
            {"borehole": "1", "layer": "1", "thickness": "1,2", "unit": "m"},
            {"borehole": "1", "layer": "2", "thickness": "3,45", "unit": "m"}
        ]);
        let (a, _) = one(layers(bare));
        assert_eq!(borders(&a), pairs(&[("0", "1,2"), ("1,2", "4,65")]));
        // The last layer goes to the end of the borehole.
        let open = json!({
            "logs": [{"borehole": "B-1", "end": "20", "unit": "ft"}],
            "log_layers": [
                {"borehole": "B-1", "layer": "clay", "top": "14", "unit": "ft"},
                {"borehole": "B-1", "layer": "sand", "top": "4.5", "unit": "ft"}
            ]
        });
        let (a, _) = one(answer(".", open));
        assert_eq!(borders(&a), pairs(&[("14", "20"), ("4.5", "14")]));
    }

    /// The Netherlands: everything by levels, whoever has noticed it.
    #[test]
    fn levels_are_known_by_their_order() {
        let sections = |water: &str| {
            json!({
                "logs": [{"borehole": "B1", "ground": "-0,45", "water": water, "end": "-6,45",
                    "unit": "m"}],
                "log_layers": [
                    {"borehole": "B1", "layer": "zand", "top": "-0,45", "bottom": "-1,30",
                        "unit": "m"},
                    {"borehole": "B1", "layer": "klei", "top": "-1,30", "bottom": "-6,45",
                        "unit": "m"}
                ]
            })
        };
        let (a, holes) = one(answer(",", sections("elevation -1,60")));
        let of = &a.reading.logs[0];
        assert_eq!(
            (&of.water[..], &of.end[..]),
            ("elevation -1,60", "elevation -6,45")
        );
        let want = [
            ("elevation -0,45", "elevation -1,30"),
            ("elevation -1,30", "elevation -6,45"),
        ];
        assert_eq!(borders(&a), pairs(&want));
        let hole = holes[&borehole_key("B1")];
        assert_eq!((hole.from(), hole.end), (Some(-450.0), Some(6000.0)));
        // Water said to be a depth is one.
        let (a, _) = one(answer(",", sections("-1,60")));
        assert_eq!(a.reading.logs[0].water, "-1,60");
        // Levels counted from the ground, though that is known over the sea.
        let own = json!({
            "logs": [{"borehole": "BS 1", "ground": "431,52", "unit": "m"}],
            "log_layers": [
                {"borehole": "BS 1", "layer": "1", "top": "0,00", "bottom": "-0,60", "unit": "m"},
                {"borehole": "BS 1", "layer": "2", "top": "-0,60", "bottom": "-5,00", "unit": "m"}
            ]
        });
        let (_, holes) = one(answer(",", own));
        let hole = holes[&borehole_key("BS 1")];
        assert_eq!((hole.from(), hole.ground()), (Some(0.0), Some(431_520.0)));
        // Rows that go down as depths do are depths, whatever was said of them.
        let depths = json!([
            {"borehole": "1", "layer": "1", "top": "elevation 0", "bottom": "elevation 1.5", "unit": "m"}
        ]);
        let (a, _) = one(answer(".", json!({"log_layers": depths})));
        assert_eq!(borders(&a), pairs(&[("0", "1.5")]));
    }

    /// China: the water by its level, the rest by depths.
    #[test]
    fn water_that_would_be_under_the_borehole_is_a_level() {
        let log = |water: &str, end: &str| {
            let of = json!([{"borehole": "ZK1", "ground": "32.50", "water": water, "end": end,
                "unit": "m"}]);
            let (a, _) = one(answer(".", json!({"logs": of})));
            a.reading.logs[0].water.clone()
        };
        assert_eq!(log("30.20", "15.0"), "elevation 30.20");
        assert_eq!(log("elevation 30.20", "15.0"), "elevation 30.20");
        assert_eq!(log("2.30", "15.0"), "2.30");
        // Said to be a level, it would be too deep for one.
        assert_eq!(log("elevation 2.30", "15.0"), "2.30");
        // Nobody can tell: it stays what it is said to be.
        assert_eq!(log("elevation 90", "15.0"), "elevation 90");
        // Without the ground there is nothing to count from, and nothing is made of it.
        let of = json!([{"borehole": "1", "water": "elevation 9.1", "unit": "m"}]);
        let (a, holes) = one(answer(".", json!({"logs": of})));
        assert_eq!(a.reading.logs[0].water, "elevation 9.1");
        assert_eq!(holes[&borehole_key("1")].ground(), None);
    }

    /// A layer that a borehole goes through twice is two, and one printed twice is one.
    #[test]
    fn a_layer_may_come_again() {
        let row = |borehole: &str, layer: &str, top: &str, bottom: &str| {
            json!({"borehole": borehole,
            "layer": layer, "top": top, "bottom": bottom, "unit": "m"})
        };
        let a = json!({"log_layers": [row("1", "2", "0", "1.0"), row("1", "3", "1.0", "2.5"),
            row("1", "2", "2.5", "4"), row("2", "2", "0", "1.0"), row("2", "2", "0", "1.2")]});
        let a = answer(".", a);
        let of = twice([&a].into_iter(), &Holes::new());
        assert_eq!(of, [(borehole_key("1"), "2".to_string())].into());
    }

    fn sample(from: i64, to: Option<i64>, v: Value) -> Found<usize> {
        let mut of = json!({"from_mm": from, "to_mm": to.unwrap_or(from + 450), "method": "",
            "uscs": null, "n": null, "w_pct": null, "ll_pct": null, "pl_pct": null,
            "gamma_kn_m3": null, "uc_pocket_kpa": null, "src": {"page": from}});
        for (k, v) in v.as_object().unwrap() {
            of[k] = v.clone();
        }
        Found {
            of: from as usize,
            sample: serde_json::from_value(of).unwrap(),
            one_depth: to.is_none(),
            by_scale: false,
        }
    }

    /// What `in_order` makes of samples: from, to, blows, water content; and those it cut.
    type Row = (i64, i64, Option<u32>, Option<f64>);
    fn ordered(all: Vec<Found<usize>>) -> (Vec<Row>, Vec<(usize, i64)>) {
        let (out, cut) = in_order(all);
        let row = |(_, s): &(usize, Sample)| (s.from_mm.0, s.to_mm.0, s.n, s.w_pct.map(|v| v.0));
        let cut = cut.into_iter().map(|(of, to)| (of, to.0));
        (out.iter().map(row).collect(), cut.collect())
    }

    #[test]
    fn samples_stand_one_under_another() {
        // The end that was taken by a rule gives way, and so does a printed one, which is told.
        let all = vec![
            sample(1000, None, json!({"w_pct": 18.0})),
            sample(600, None, json!({"n": 9})),
            sample(2000, Some(3000), json!({"w_pct": 12.0})),
            sample(2500, Some(2950), json!({"n": 21})),
        ];
        let want = vec![
            (600, 1000, Some(9), None),
            (1000, 1450, None, Some(18.0)),
            (2000, 2500, None, Some(12.0)),
            (2500, 2950, Some(21), None),
        ];
        assert_eq!(ordered(all), (want, vec![(2000, 3000)]));
        assert_eq!(ordered(Vec::new()), (vec![], vec![]));
    }

    #[test]
    fn a_test_by_the_scale_is_of_the_sample_beside_it() {
        let scaled = |from: i64, v: Value| Found {
            by_scale: true,
            ..sample(from, None, v)
        };
        // The laboratory prints 5 to 6.5 feet, and the log has the blows beside 5.7.
        let all = || {
            vec![
                sample(1524, Some(1981), json!({"w_pct": 21.0, "uscs": "CL"})),
                scaled(1737, json!({"n": 9, "method": "ss"})),
                scaled(3261, json!({"n": 14})),
            ]
        };
        let want = vec![
            (1524, 1981, Some(9), Some(21.0)),
            (3261, 3711, Some(14), None),
        ];
        assert_eq!(ordered(all()), (want, vec![]));
        let (of, _) = in_order(all());
        assert_eq!((of[0].1.method.as_str(), of[0].1.src.page), ("ss", 1737));
        // What says something else is another sample, and so is one too far away.
        let mut other = all();
        other[0].sample.uscs = Some("ML".into());
        other[1].sample.uscs = Some("CL".into());
        other[1].sample.w_pct = None;
        assert_eq!(ordered(other).0.len(), 3);
        let far = vec![
            sample(1000, None, json!({"w_pct": 18.0})),
            scaled(600, json!({"n": 9})),
        ];
        assert_eq!(ordered(far).0.len(), 2);
        // Refused by the ground is blown too.
        let mut twice = all();
        twice[0].sample.refusal = true;
        assert_eq!(ordered(twice).0.len(), 3);
    }

    #[test]
    fn samples_have_levels_too() {
        let of = |from: &str, to: &str| {
            let v = json!({
                "logs": [{"borehole": "1", "ground": "12.4", "end": "15", "unit": "m"}],
                "samples": [{"borehole": "1", "from": from, "to": to, "unit": "m"}]
            });
            let (a, _) = one(answer(".", v));
            let l = &a.reading.samples[0];
            (l.from.clone(), l.to.clone())
        };
        let own = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(of("10.4", "9.95"), own("elevation 10.4", "elevation 9.95"));
        assert_eq!(of("elevation 10.4", ""), own("elevation 10.4", ""));
        assert_eq!(of("1.50", "1.95"), own("1.50", "1.95"));
        assert_eq!(of("elevation 1.50", "elevation 1.95"), own("1.50", "1.95"));
    }
}
