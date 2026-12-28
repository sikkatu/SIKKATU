// SPDX-License-Identifier: AGPL-3.0-or-later
//! Charts of lines on which a factor is the same: how much of its capacity a unit gives when the
//! pipes are so long and the indoor units so much higher or lower. Makers of VRF draw them and
//! print no table, and a person who takes the numbers off by eye is out by a hundredth or two.
//! Where the file has the drawing itself and no picture of it, the lines are known as exactly as
//! they were drawn: the scales are found by their numbers, and each line by the factor printed at
//! its end, at both ends the same.

use sikkatu_brief::grids::{is_figure, Area};
use sikkatu_brief::pdf::{Page, Stroke, Turned};

use crate::printed::clean;

/// A line of a chart: its factor, and its points from the top down, how far along the lower scale
/// and up the other each is.
#[derive(Clone, Debug, PartialEq)]
pub struct Isoline {
    pub rate: f64,
    pub points: Vec<[f64; 2]>,
    /// Whether the factor is printed at both of its ends.
    pub twice: bool,
}

/// A chart of a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub title: String,
    pub lines: Vec<Isoline>,
    /// Where on the page it is, between the ends of its scales.
    pub area: Area,
}

/// A number printed in a chart or beside it, and the middle of it.
#[derive(Clone, Debug)]
struct Label {
    v: f64,
    /// Whether it has a decimal mark: a factor, and no number of a scale.
    parted: bool,
    x: f64,
    y: f64,
    /// Its right edge, and the line of the page it stands in.
    right: f64,
    line: usize,
}

/// A scale: `v = a * place + b`, from its first number to its last.
#[derive(Clone, Copy, Debug)]
struct Scale {
    a: f64,
    b: f64,
    /// The least and the greatest number of it.
    low: f64,
    high: f64,
}

impl Scale {
    fn at(&self, place: f64) -> f64 {
        self.a * place + self.b
    }

    fn place(&self, v: f64) -> f64 {
        (v - self.b) / self.a
    }

    /// How long it is on the page.
    fn long(&self) -> f64 {
        ((self.high - self.low) / self.a).abs()
    }
}

/// The least numbers a scale has.
const SCALE_MIN: usize = 4;
/// A factor of capacity is no more and no less than these.
const FACTORS: std::ops::RangeInclusive<f64> = 0.3..=1.3;
/// The least lines of a chart.
const LINES_MIN: usize = 3;

/// The numbers of a word: two that stand so near that they are one word are `0.850.84`.
fn numbers_in(text: &str) -> Vec<(f64, bool)> {
    let t = text
        .replace(['\u{2212}', '\u{2013}', '\u{2010}'], "-")
        .replace(',', ".");
    let one = |t: &str| {
        t.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| (v, t.contains('.')))
    };
    if let Some(n) = one(&t) {
        return vec![n];
    }
    let n = t.matches('.').count();
    let len = t.len() / n.max(1);
    if n < 2 || !t.is_ascii() || len * n != t.len() {
        return Vec::new();
    }
    let all: Option<Vec<(f64, bool)>> = (0..n).map(|k| one(&t[k * len..(k + 1) * len])).collect();
    all.unwrap_or_default()
}

fn labels(page: &Page) -> Vec<Label> {
    let mut out = Vec::new();
    let mut put = |text: &str, x: (i32, i32), y: f64, line: usize| {
        let all = numbers_in(text);
        let (from, wide) = (
            f64::from(x.0),
            f64::from(x.1 - x.0) / all.len().max(1) as f64,
        );
        for (k, (v, parted)) in all.into_iter().enumerate() {
            out.push(Label {
                v,
                parted,
                x: from + wide * (k as f64 + 0.5),
                y,
                right: from + wide * (k as f64 + 1.0),
                line,
            });
        }
    };
    for (i, p) in page.places.iter().enumerate() {
        for w in p.words.iter().filter(|w| w.turned == Turned::No) {
            put(&w.text, (w.from, w.to), f64::from(p.y), i);
        }
    }
    for s in &page.sides {
        let y = f64::from(s.top + s.bottom) / 2.0;
        put(&s.word.text, (s.word.from, s.word.to), y, usize::MAX);
    }
    out
}

/// The scales that numbers at places make, the longest first, with those that are of each. A
/// scale may stop and begin again: a chart is drawn in two halves with a gap between.
fn scales(all: &[(f64, f64)]) -> Vec<(Scale, Vec<usize>)> {
    let mut left: Vec<usize> = (0..all.len()).collect();
    let mut out = Vec::new();
    while left.len() >= SCALE_MIN {
        let mut best: Option<(Scale, Vec<usize>)> = None;
        for (n, i) in left.iter().enumerate() {
            for j in &left[n + 1..] {
                let ((p, v), (q, w)) = (all[*i], all[*j]);
                if (p - q).abs() < 1.0 || v == w {
                    continue;
                }
                let a = (w - v) / (q - p);
                let b = v - a * p;
                let step = (w - v).abs().min(10.0);
                let own = |k: &&usize| (a * all[**k].0 + b - all[**k].1).abs() < 0.15 * step;
                let of: Vec<usize> = left.iter().filter(own).copied().collect();
                if of.len() >= SCALE_MIN && best.as_ref().is_none_or(|(_, o)| of.len() > o.len()) {
                    best = Some((fitted(all, &of), of));
                }
            }
        }
        let Some((scale, of)) = best else {
            break;
        };
        left.retain(|i| !of.contains(i));
        out.push((scale, of));
    }
    out
}

/// The line that fits the numbers best.
fn fitted(all: &[(f64, f64)], of: &[usize]) -> Scale {
    let n = of.len() as f64;
    let mean = |f: &dyn Fn((f64, f64)) -> f64| of.iter().map(|i| f(all[*i])).sum::<f64>() / n;
    let (p, v) = (mean(&|x| x.0), mean(&|x| x.1));
    let a = mean(&|x| (x.0 - p) * (x.1 - v)) / mean(&|x| (x.0 - p) * (x.0 - p));
    let values = || of.iter().map(|i| all[*i].1);
    Scale {
        a,
        b: v - a * p,
        low: values().fold(f64::MAX, f64::min),
        high: values().fold(f64::MIN, f64::max),
    }
}

/// `scale` with its zero on the line that is drawn there: a number stands a little beside its
/// mark.
fn on_line(scale: Scale, lines: impl Iterator<Item = f64>) -> Scale {
    let zero = scale.place(0.0);
    let near = |p: &f64| (p - zero).abs() < 0.045 * scale.long();
    let own = lines
        .filter(near)
        .min_by(|a, b| (a - zero).abs().total_cmp(&(b - zero).abs()));
    match own {
        Some(p) => Scale {
            b: -scale.a * p,
            ..scale
        },
        None => scale,
    }
}

/// A piece of a line, its upper end first.
type Piece = ((f64, f64), (f64, f64));

/// The pieces of steep lines, those that go on from one another put together.
fn steep(strokes: &[Stroke]) -> Vec<Piece> {
    let of = |s: &Stroke| {
        let end = |p: (i32, i32)| (f64::from(p.0), f64::from(p.1));
        let (a, b) = (end(s.from), end(s.to));
        if a.1 <= b.1 {
            (a, b)
        } else {
            (b, a)
        }
    };
    let mut all: Vec<Piece> = strokes
        .iter()
        .map(of)
        .filter(|(a, b)| (a.0 - b.0).abs() <= 0.6 * (b.1 - a.1))
        .collect();
    all.sort_by(|a, b| a.0 .1.total_cmp(&b.0 .1).then(a.0 .0.total_cmp(&b.0 .0)));
    let mut out: Vec<Piece> = Vec::new();
    for (a, b) in all {
        let lean = |p: &Piece| (p.1 .0 - p.0 .0) / (p.1 .1 - p.0 .1);
        let goes_on = |p: &&mut Piece| {
            let near = (p.1 .0 - a.0).abs() < 12.0 && (p.1 .1 - a.1).abs() < 12.0;
            near && (lean(p) - lean(&(a, b))).abs() < 0.03
        };
        // The same line drawn twice.
        let twin = |p: &Piece| {
            let near =
                |x: (f64, f64), y: (f64, f64)| (x.0 - y.0).abs() < 4.0 && (x.1 - y.1).abs() < 4.0;
            near(p.0, a) && near(p.1, b)
        };
        if out.iter().any(twin) {
            continue;
        }
        match out.iter_mut().find(goes_on) {
            Some(p) => p.1 = b,
            None => out.push((a, b)),
        }
    }
    out
}

/// The factors printed at the ends of lines, both from the left: each its own. The ends of lines
/// that go out of the chart have none.
fn at_ends(ends: &[(f64, f64)], printed: &[&Label]) -> Option<Vec<f64>> {
    let mut printed: Vec<&&Label> = printed.iter().collect();
    printed.sort_by(|a, b| a.x.total_cmp(&b.x));
    (printed.len() == ends.len()).then(|| printed.iter().map(|l| l.v).collect())
}

/// The lines in the box of two scales, with their factors.
fn within(across: &Scale, up: &Scale, all: &[Piece], factors: &[Label]) -> Option<Vec<Isoline>> {
    let (wide, high) = (across.long(), up.long());
    let (l, h) = (|x: f64| across.at(x), |y: f64| up.at(y));
    let part = |v: f64, s: &Scale| v / (s.high - s.low).abs();
    let own = |p: &&Piece| {
        let (a, b) = **p;
        let edge = |x: f64| {
            let zero = part(l(x), across).abs() < 0.006;
            zero || part(l(x) - across.high, across).abs() < 0.006
        };
        let inside = [a, b].iter().all(|e| {
            let (x, y) = (l(e.0), h(e.1));
            x > across.low.min(0.0) - 0.01 * across.high
                && x < across.high * 1.08
                && y > up.low - 0.03 * (up.high - up.low)
                && y < up.high + 0.03 * (up.high - up.low)
        });
        inside && b.1 - a.1 > 0.02 * high && !(edge(a.0) && edge(b.0))
    };
    let mut lines: Vec<Piece> = all.iter().filter(own).copied().collect();
    if lines.len() < LINES_MIN {
        return None;
    }
    lines.sort_by(|a, b| (a.0 .0 + a.1 .0).total_cmp(&(b.0 .0 + b.1 .0)));
    // A factor belongs to the end it stands nearest to.
    let far = |e: (f64, f64), f: &Label| {
        let (x, y) = ((e.0 - f.x) / wide, (e.1 - f.y) / high);
        x * x + y * y
    };
    let nearest = |f: &Label, lower: bool| {
        let ends = lines.iter().map(|p| if lower { p.1 } else { p.0 });
        ends.map(|e| far(e, f)).fold(f64::MAX, f64::min)
    };
    let near = factors
        .iter()
        .filter(|f| nearest(f, true).min(nearest(f, false)) < 0.06);
    let (lower, upper): (Vec<&Label>, Vec<&Label>) =
        near.partition(|f| nearest(f, true) < nearest(f, false));
    // Those ends that are within the chart.
    let shown = |e: (f64, f64)| l(e.0) <= across.high * 1.004;
    let of = |lower_end: bool, printed: &[&Label]| -> Vec<Option<f64>> {
        let end = |p: &Piece| if lower_end { p.1 } else { p.0 };
        let own: Vec<usize> = (0..lines.len())
            .filter(|i| shown(end(&lines[*i])))
            .collect();
        let ends: Vec<(f64, f64)> = own.iter().map(|i| end(&lines[*i])).collect();
        let mut out = vec![None; lines.len()];
        for (i, v) in own.iter().zip(at_ends(&ends, printed).unwrap_or_default()) {
            out[*i] = Some(v);
        }
        out
    };
    let (over, under) = (of(false, &upper), of(true, &lower));
    // An end on the zero of a scale is on it, and not a hair beside.
    let round = |v: f64| {
        if v.abs() < 0.3 {
            0.0
        } else {
            libm::round(v * 100.0) / 100.0
        }
    };
    let mut out: Vec<Isoline> = Vec::new();
    for (i, (a, b)) in lines.iter().enumerate() {
        let rate = match (over[i], under[i]) {
            (Some(x), Some(y)) if x != y => return None,
            (x, y) => x.or(y)?,
        };
        // The part of a line that is drawn beyond the last number is not of the chart.
        let end = |e: (f64, f64), o: (f64, f64)| {
            let (x, y) = (l(e.0), h(e.1));
            if x <= across.high {
                return [round(x), round(y)];
            }
            let (u, w) = (l(o.0), h(o.1));
            let t = (across.high - u) / (x - u);
            [across.high, round(w + t * (y - w))]
        };
        out.push(Isoline {
            rate,
            points: vec![end(*a, *b), end(*b, *a)],
            twice: over[i].is_some() && under[i].is_some(),
        });
    }
    // The longer the pipe, the less is left. Between two lines of one factor it is the same: the
    // further one says how far.
    let falls = out.windows(2).all(|w| w[0].rate >= w[1].rate);
    let last = |i: &usize| out.get(i + 1).is_none_or(|n| n.rate != out[*i].rate);
    let own: Vec<usize> = (0..out.len()).filter(last).collect();
    falls.then(|| own.into_iter().map(|i| out[i].clone()).collect())
}

/// The titles of the figures of a page: each with where it begins, where it ends and how far down
/// it is. Two may stand on one line.
fn titles(page: &Page) -> Vec<(String, f64, f64, f64)> {
    let mut out = Vec::new();
    for p in &page.places {
        let mut own: Vec<(String, f64, f64, f64)> = Vec::new();
        for w in &p.words {
            if is_figure(&w.text) {
                own.push((String::new(), f64::from(w.from), 0.0, f64::from(p.y)));
            }
            if let Some(t) = own.last_mut() {
                t.0 = format!("{} {}", t.0, w.text).trim_start().to_string();
                t.2 = f64::from(w.to);
            }
        }
        out.extend(own.into_iter().map(|t| (clean(&t.0), t.1, t.2, t.3)));
    }
    out
}

/// The charts of a page whose lines and factors are all told.
pub fn find(page: &Page) -> Vec<Chart> {
    let all = labels(page);
    let (factors, whole): (Vec<Label>, Vec<Label>) = all.into_iter().partition(|l| l.parted);
    let factors: Vec<Label> = factors
        .into_iter()
        .filter(|f| FACTORS.contains(&f.v))
        .collect();
    if factors.len() < LINES_MIN || page.strokes.is_empty() {
        return Vec::new();
    }
    // The standing scales: numbers under one another with one right edge.
    let mut stood: Vec<(Scale, f64)> = Vec::new();
    let mut used: Vec<usize> = Vec::new();
    let mut by_edge: Vec<usize> = (0..whole.len())
        .filter(|i| whole[*i].line != usize::MAX)
        .collect();
    by_edge.sort_by(|a, b| whole[*a].right.total_cmp(&whole[*b].right));
    while let Some(first) = by_edge.first().copied() {
        let edge = whole[first].right;
        let (group, rest): (Vec<usize>, Vec<usize>) = by_edge
            .into_iter()
            .partition(|i| whole[*i].right - edge < 30.0);
        by_edge = rest;
        let places: Vec<(f64, f64)> = group.iter().map(|i| (whole[*i].y, whole[*i].v)).collect();
        for (scale, of) in scales(&places) {
            // It grows upwards, and has its zero.
            if scale.a < 0.0 && scale.low <= 0.0 && scale.high >= 0.0 {
                used.extend(of.iter().map(|i| group[*i]));
                stood.push((scale, edge));
            }
        }
    }
    // The lying ones: numbers of one line of the page that grow to the right.
    let mut lay: Vec<(Scale, f64, f64)> = Vec::new();
    let mut of_line: Vec<usize> = Vec::new();
    let rest: Vec<usize> = (0..whole.len())
        .filter(|i| !used.contains(i) && whole[*i].line != usize::MAX)
        .collect();
    for (k, i) in rest.iter().enumerate() {
        let goes_on = of_line
            .last()
            .is_some_and(|o| whole[*o].line == whole[*i].line && whole[*o].v < whole[*i].v);
        if !goes_on {
            of_line.clear();
        }
        of_line.push(*i);
        let next = rest.get(k + 1).map(|n| &whole[*n]);
        let ends = next.is_none_or(|n| n.line != whole[*i].line || n.v <= whole[*i].v);
        if ends && of_line.len() >= SCALE_MIN {
            let places: Vec<(f64, f64)> =
                of_line.iter().map(|i| (whole[*i].x, whole[*i].v)).collect();
            let longest = scales(&places).into_iter().next();
            if let Some((scale, _)) = longest
                .filter(|(s, of)| s.a > 0.0 && s.low >= 0.0 && of.len() * 3 >= of_line.len() * 2)
            {
                lay.push((scale, whole[*i].y, whole[of_line[0]].x));
            }
        }
    }
    let pieces = steep(&page.strokes);
    let titles = titles(page);
    let mut out: Vec<(Chart, f64)> = Vec::new();
    for (across, y, x) in &lay {
        // The place of a standing line, and of a lying one that goes through half of the chart.
        let standing = |s: &Stroke| {
            let (a, b) = (s.from.0, s.to.0);
            ((a - b).abs() < 4).then(|| f64::from(a + b) / 2.0)
        };
        let (from, to) = (across.place(across.low), across.place(across.high));
        let lying = |s: &Stroke| {
            let (a, b) = (
                f64::from(s.from.0.min(s.to.0)),
                f64::from(s.from.0.max(s.to.0)),
            );
            let own = b.min(to) - a.max(from) > 0.5 * (to - from);
            (own && (s.from.1 - s.to.1).abs() < 4).then(|| f64::from(s.from.1 + s.to.1) / 2.0)
        };
        // The scale at its left that is nearest to it, in both of its halves.
        let beside = |(up, edge): &&(Scale, f64)| {
            let (top, foot) = (up.place(up.high), up.place(up.low));
            *edge < x + 0.1 * across.long()
                && x - edge < 0.3 * across.long()
                && *y > top - 0.5 * up.long()
                && *y < foot + 0.5 * up.long()
        };
        let across = on_line(*across, page.strokes.iter().filter_map(standing));
        let mut lines: Vec<Isoline> = Vec::new();
        let (mut top, mut foot) = (f64::MAX, f64::MIN);
        // The upper half first.
        let mut halves: Vec<&(Scale, f64)> = stood.iter().filter(beside).collect();
        halves.sort_by(|a, b| b.0.high.total_cmp(&a.0.high));
        for (up, _) in halves {
            let up = on_line(*up, page.strokes.iter().filter_map(lying));
            for one in within(&across, &up, &pieces, &factors).unwrap_or_default() {
                match lines.iter_mut().find(|l| l.rate == one.rate) {
                    Some(l) => {
                        l.points.extend(one.points);
                        l.twice = true;
                    }
                    None => lines.push(one),
                }
            }
            (top, foot) = (top.min(up.place(up.high)), foot.max(up.place(up.low)));
        }
        for l in &mut lines {
            l.points.sort_by(|a, b| b[1].total_cmp(&a[1]));
        }
        lines.sort_by(|a, b| b.rate.total_cmp(&a.rate));
        if lines.len() < LINES_MIN {
            continue;
        }
        // The title over it; with none over it, the one under it.
        let over_it = |t: &&(String, f64, f64, f64)| t.1 < to && t.2 > from - 0.3 * (to - from);
        let own = titles.iter().filter(over_it);
        let above = own
            .clone()
            .filter(|t| t.3 < top && top - t.3 < 0.4 * (foot - top));
        let above = above.max_by(|a, b| a.3.total_cmp(&b.3));
        let below = || {
            own.filter(|t| t.3 > foot)
                .min_by(|a, b| a.3.total_cmp(&b.3))
        };
        let title = above
            .or_else(below)
            .map(|t| t.0.clone())
            .unwrap_or_default();
        let chart = Chart {
            title,
            lines,
            area: [from, top, to, foot].map(|v| v as i32),
        };
        out.push((chart, top * 1e6 + from));
    }
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out.into_iter().map(|(c, _)| c).collect()
}

/// Where the factor `rate` is printed in the chart called `title`, at the ends of its line.
pub fn signs(page: &Page, title: &str, rate: f64) -> Vec<Area> {
    let Some(chart) = find(page).into_iter().find(|c| c.title == title) else {
        return Vec::new();
    };
    // They stand on the border of the chart or a little outside.
    let [left, top, right, bottom] = chart.area.map(f64::from);
    let (across, down) = (0.12 * (right - left), 0.12 * (bottom - top));
    let own = |l: &Label| {
        l.parted
            && (l.v - rate).abs() < 1e-9
            && (left - across..=right + across).contains(&l.x)
            && (top - down..=bottom + down).contains(&l.y)
    };
    let around = |l: Label| {
        let half = (l.right - l.x).max(60.0);
        [l.x - half, l.y - 70.0, l.x + half, l.y + 70.0].map(|v| v as i32)
    };
    labels(page).into_iter().filter(own).map(around).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_brief::pdf::{Place, Word};

    /// A line of a chart: its factor and its ends.
    type Drawn = (&'static str, (i32, i32), (i32, i32));

    /// A page with a chart: a metre is ten along and ten down, its zero at 1000 and 2000.
    fn page(lines: &[Drawn], upper: &[&str], lower: &[&str]) -> Page {
        let mut page = Page::of_lines(1, Vec::new());
        let word = |text: &str, x: i32| Word {
            from: x - 40,
            to: x + 40,
            text: text.to_string(),
            turned: Turned::No,
        };
        let at = |(l, h): (i32, i32)| (1000 + 10 * l, 2000 - 10 * h);
        let mut put = |y: i32, words: Vec<Word>| page.places.push(Place { y, words });
        let title = "Figure 5: Rate of change in cooling capacity"
            .split(' ')
            .enumerate();
        put(
            1300,
            title.map(|(i, w)| word(w, 1000 + 100 * i as i32)).collect(),
        );
        // The factor of a line a little beyond its end.
        for (own, low) in [(upper, false), (lower, true)] {
            for (t, l) in own.iter().zip(lines) {
                let (x, y) = at(if low { l.2 } else { l.1 });
                put(if low { y + 90 } else { y - 90 }, vec![word(t, x)]);
            }
        }
        for h in (-4..=4).rev() {
            put(2000 - 100 * h, vec![word(&(10 * h).to_string(), 900)]);
        }
        put(
            2040,
            (0..=10)
                .map(|l| word(&(10 * l).to_string(), 1000 + 100 * l))
                .collect(),
        );
        page.places.sort_by_key(|p| p.y);
        page.strokes = lines
            .iter()
            .map(|l| Stroke {
                from: at(l.1),
                to: at(l.2),
            })
            .collect();
        // The axes, and the edge of the chart.
        for (from, to) in [
            ((0, 40), (0, -40)),
            ((0, 0), (100, 0)),
            ((100, 40), (100, -40)),
        ] {
            page.strokes.push(Stroke {
                from: at(from),
                to: at(to),
            });
        }
        page
    }

    const LINES: [Drawn; 4] = [
        ("0.98", (20, 20), (24, -24)),
        ("0.95", (45, 40), (53, -40)),
        ("0.92", (70, 40), (78, -40)),
        ("0.90", (90, 40), (98, -40)),
    ];

    #[test]
    fn the_lines_of_a_chart_are_read_with_their_factors() {
        let named = ["0.98", "0.95", "0.92", "0.90"];
        let all = find(&page(&LINES, &named, &named));
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].title, "Figure 5: Rate of change in cooling capacity");
        let rates: Vec<f64> = all[0].lines.iter().map(|l| l.rate).collect();
        assert_eq!(rates, [0.98, 0.95, 0.92, 0.9]);
        assert_eq!(all[0].lines[1].points, [[45.0, 40.0], [53.0, -40.0]]);
        assert!(all[0].lines.iter().all(|l| l.twice));
        // At one end only.
        let once = find(&page(&LINES, &named, &[]));
        assert!(once[0].lines.iter().all(|l| !l.twice));
    }

    #[test]
    fn a_chart_that_does_not_agree_with_itself_is_not_read() {
        let named = ["0.98", "0.95", "0.92", "0.90"];
        // Another factor at the other end, a factor that grows, a line nobody names.
        assert!(find(&page(&LINES, &named, &["0.98", "0.95", "0.93", "0.90"])).is_empty());
        let grows = ["0.98", "0.95", "0.96", "0.90"];
        assert!(find(&page(&LINES, &grows, &grows)).is_empty());
        assert!(find(&page(&LINES, &named[..3], &[])).is_empty());
    }

    #[test]
    fn numbers_that_touch_are_parted() {
        assert_eq!(numbers_in("0.850.84"), [(0.85, true), (0.84, true)]);
        assert_eq!(numbers_in("\u{2212}40"), [(-40.0, false)]);
        assert!(numbers_in("9.3.1").is_empty() && numbers_in("mm").is_empty());
    }
}
