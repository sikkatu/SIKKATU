// SPDX-License-Identifier: AGPL-3.0-or-later
//! A sheet of drawings for a screen (PR 6.9): its DXF is read group by group the way
//! [`crate::legible`] reads it, and is a picture then (SVG). So what is seen is what is in the
//! file, and a sheet that is drawn by [`crate::paper`] tomorrow is seen as those of today are.
//!
//! All lines of a kind are one path, whose class says what it is: `body`, `note`, `dim`, `axis`,
//! `hidden`, `frame`, `hatch`, `solid` or `glass`, and `thick`, `usual` or `thin`. However near one looks,
//! a line stays as thick as it is, as in any CAD. The colours are attributes, ink on paper, and
//! the style of a page goes over them.
//!
//! A sheet names other sheets, `R-08` under the number of a joint, and the members it shows,
//! `RA1`: such a text says so (`data-sheet`, `data-part`), and a finger goes on from there. A
//! text tells how much room it has (`data-room`): the letters of a screen may be wider than those
//! the sheet was made for.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::Serialize;

use crate::form::Stand;
use crate::legible::{paragraph, shown, Entity};
use crate::paper::{line_of, wide, P2};
use crate::picture::escaped;

/// The longer side of a sheet in its picture: hundredths of a millimetre of an A3.
const LONG: f64 = 42_000.0;
/// How high a capital letter is by the size of its font, in the fonts of a screen.
const CAPITAL: f64 = 0.72;
/// From one row of a paragraph to the next, by the height of its letters, as CAD has it.
const ROW: f64 = 5.0 / 3.0;
/// A hatch of more lines than that is none.
const HATCH_MAX: f64 = 4_000.0;

/// What a sheet is called: what its title block says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Head {
    /// `R-04`.
    pub number: String,
    pub title: String,
}

/// What a word of a sheet is, for whoever goes on from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// The number of another sheet.
    Sheet,
    /// The mark of a member.
    Part,
}

impl Word {
    fn attribute(self) -> &'static str {
        match self {
            Word::Sheet => "data-sheet",
            Word::Part => "data-part",
        }
    }
}

/// The words of a text that may be the name of something: `R-08`, `RA1`.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .filter(|w| !w.is_empty())
}

/// A sheet that was read.
pub struct Sheet<'a> {
    all: Vec<Entity<'a>>,
    /// Where its paper is in the drawing.
    stand: Stand,
    head: Head,
}

/// What the title block says ([`crate::form`]): the number of the sheet, and its name without the
/// scale behind it. A sheet from before PR 6.4, as a run or a release may still have one, has a block
/// of 180 by 30: the number is in the middle of it above, the name on the left.
fn head(all: &[Entity], stand: &Stand) -> Head {
    let (mut number, mut rows) = (stand.said(all, "7"), stand.said(all, "4"));
    if number.is_empty() {
        number = stand.within(all, [125.0, 18.0, 155.0, 30.0]);
        rows = stand.within(all, [5.0, 6.0, 125.0, 19.0]);
    }
    let mut title = String::new();
    for row in rows {
        // Chinese breaks where there is no space.
        let apart = title.chars().last().is_some_and(|c| (c as u32) < 0x2e80);
        if apart {
            title.push(' ');
        }
        title.push_str(row);
    }
    if let Some((name, _)) = title.rsplit_once(" (1:") {
        title.truncate(name.len());
    }
    Head {
        number: number.concat(),
        title,
    }
}

/// The lines of a picture by their kinds, from the lowest up.
#[derive(Default)]
struct Lines(BTreeMap<(u8, &'static str, &'static str), String>);

impl Lines {
    /// The path of the lines `kind` as thick as `ink`.
    fn of(&mut self, kind: &'static str, ink: &'static str) -> &mut String {
        let over = match kind {
            "glass" => 0,
            "hatch" => 1,
            "axis" | "hidden" => 2,
            "dim" | "note" => 3,
            "body" => 4,
            _ => 5,
        };
        self.0.entry((over, kind, ink)).or_default()
    }

    fn written(&self, out: &mut String) {
        for ((_, kind, ink), path) in &self.0 {
            let (stroke, dashes) = match *kind {
                "glass" => ("none", ""),
                "hatch" => ("#a9b2b6", ""),
                "axis" => ("#8a3b34", " stroke-dasharray=\"11 3 1.5 3\""),
                "hidden" => ("#6d7a80", " stroke-dasharray=\"5 3\""),
                "dim" => ("#4a6a86", ""),
                _ => ("#1a2226", ""),
            };
            let wide = match *ink {
                "thick" => "2",
                "usual" => "1.2",
                _ => "0.7",
            };
            let fill = match *kind {
                "solid" => stroke,
                "glass" => "#dbe6ec",
                _ => "none",
            };
            let _ = write!(
                out,
                "<path class=\"{kind} {ink}\" d=\"{path}\" fill=\"{fill}\" stroke=\"{stroke}\" \
                 stroke-width=\"{wide}\"{dashes} vector-effect=\"non-scaling-stroke\"/>"
            );
        }
    }
}

/// How the points of a file come into its picture, `y` downwards.
struct Eye {
    left: f64,
    top: f64,
    k: f64,
}

impl Eye {
    fn at(&self, p: P2) -> [i64; 2] {
        let round = |v: f64| (v * self.k).round() as i64;
        [round(p[0] - self.left), round(self.top - p[1])]
    }

    fn line(&self, path: &mut String, points: &[P2], closed: bool) {
        for (i, p) in points.iter().enumerate() {
            let [x, y] = self.at(*p);
            let _ = write!(path, "{}{x} {y}", if i == 0 { 'M' } else { 'L' });
        }
        if closed {
            path.push('Z');
        }
    }

    /// Counterclockwise from one angle to the other, radians.
    fn arc(&self, path: &mut String, at: P2, r: f64, from: f64, to: f64) {
        let on = |a: f64| self.at([at[0] + libm::cos(a) * r, at[1] + libm::sin(a) * r]);
        let turn = (to - from).rem_euclid(core::f64::consts::TAU);
        let ([x0, y0], [x1, y1]) = (on(from), on(to));
        let (r, large) = (
            (r * self.k).round(),
            i32::from(turn > core::f64::consts::PI),
        );
        let _ = write!(path, "M{x0} {y0}A{r} {r} 0 {large} 0 {x1} {y1}");
    }
}

/// The lines of a hatch inside the rings `inside`: a family of them at `angle` degrees, one
/// through `base` and the next one `offset` from it, whole or of `dashes`.
fn hatched(inside: &[Vec<P2>], angle: f64, base: P2, offset: P2, dashes: &[f64]) -> Vec<[P2; 2]> {
    let (sin, cos) = libm::sincos(angle.to_radians());
    let along = |p: P2| p[0] * cos + p[1] * sin;
    let across = |p: P2| p[1] * cos - p[0] * sin;
    let step = across(offset);
    let mut out = Vec::new();
    if step.abs() < 1e-9 {
        return out;
    }
    let far = inside
        .iter()
        .flatten()
        .map(|p| (across(*p) - across(base)) / step);
    let (lo, hi) = far.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    if lo > hi || hi - lo > HATCH_MAX {
        return out;
    }
    let sum: f64 = dashes.iter().map(|d| d.abs()).sum();
    let mut n = lo.ceil();
    while n <= hi {
        let v = across(base) + n * step;
        let mut cuts: Vec<f64> = Vec::new();
        for ring in inside {
            for (i, a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                let (va, vb) = (across(*a), across(b));
                // A corner on the line belongs to one of its two sides.
                if (va <= v) != (vb <= v) {
                    let t = (v - va) / (vb - va);
                    cuts.push(along(*a) + (along(b) - along(*a)) * t);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        let on = |u: f64| [u * cos - v * sin, u * sin + v * cos];
        for [from, to] in cuts.as_chunks().0 {
            let (from, to) = (*from, *to);
            if sum < 1e-6 || (to - from) / sum > HATCH_MAX {
                out.push([on(from), on(to)]);
                continue;
            }
            let begins = along(base) + n * along(offset);
            let mut u = begins + ((from - begins) / sum).floor() * sum;
            while u < to {
                for d in dashes {
                    let (a, b) = (u.max(from), (u + d.abs()).min(to));
                    if *d >= 0.0 && a < b {
                        out.push([on(a), on(b)]);
                    }
                    u += d.abs();
                }
            }
        }
        n += 1.0;
    }
    out
}

/// A hatch: its rings, and the families of its lines; none of them for one that is filled.
fn hatch(e: &Entity) -> (Vec<Vec<P2>>, Vec<[P2; 2]>) {
    let mut rings: Vec<Vec<P2>> = Vec::new();
    let mut lines = Vec::new();
    // Its first point is the height it lies at; the rings begin after their number.
    let from = e.groups.iter().position(|g| g.0 == 91).unwrap_or(0);
    let mut x = 0.0;
    let (mut angle, mut base, mut offset) = (None, [0.0; 2], [0.0; 2]);
    let mut dashes: Vec<f64> = Vec::new();
    let mut all: Vec<(f64, P2, P2, Vec<f64>)> = Vec::new();
    for (code, text) in &e.groups[from..] {
        let v: f64 = text.trim().parse().unwrap_or(0.0);
        match code {
            92 => rings.push(Vec::new()),
            10 => x = v,
            20 => {
                if let Some(ring) = rings.last_mut() {
                    ring.push([x, v]);
                }
            }
            53 => {
                if let Some(angle) = angle.replace(v) {
                    all.push((angle, base, offset, std::mem::take(&mut dashes)));
                }
            }
            43 => base[0] = v,
            44 => base[1] = v,
            45 => offset[0] = v,
            46 => offset[1] = v,
            49 => dashes.push(v),
            _ => {}
        }
    }
    all.extend(angle.map(|angle| (angle, base, offset, dashes)));
    if e.number(70) as i64 == 0 {
        for (angle, base, offset, dashes) in all {
            lines.extend(hatched(&rings, angle, base, offset, &dashes));
        }
    }
    (rings, lines)
}

impl<'a> Sheet<'a> {
    /// The sheet in the text of the file `dxf`; none for a file that is no sheet of ours.
    pub fn read(dxf: &'a str) -> Option<Sheet<'a>> {
        let all = shown(dxf);
        let stand = Stand::of(&all)?;
        let head = head(&all, &stand);
        let sheet = Sheet { all, stand, head };
        (!sheet.head.number.is_empty()).then_some(sheet)
    }

    pub fn head(&self) -> &Head {
        &self.head
    }

    /// The size of its paper, mm, and how many times as small the house is on it.
    pub fn paper(&self) -> ([f64; 2], f64) {
        let [lo, hi] = self.stand.edge;
        let size = [0, 1].map(|c| ((hi[c] - lo[c]) / self.stand.scale).round());
        (size, self.stand.scale)
    }

    /// What its paper is called: `A3`.
    pub fn format(&self) -> &'static str {
        self.stand.format
    }

    /// Every word on it.
    pub fn words(&self) -> BTreeSet<String> {
        let texts = self.all.iter().filter_map(|e| match e.kind {
            "TEXT" => e.text(1).map(Into::into),
            "MTEXT" => Some(paragraph(e).replace("\\P", " ")),
            _ => None,
        });
        let own = |text: String| words(&text).map(Into::into).collect::<Vec<String>>();
        texts.flat_map(own).collect()
    }

    /// What a row of letters leads to: the first word of it that is known. No sheet leads to
    /// itself.
    fn link<'w>(
        &self,
        row: &'w str,
        known: &dyn Fn(&str) -> Option<Word>,
    ) -> Option<(Word, &'w str)> {
        let mut all = words(row).filter(|w| *w != self.head.number);
        all.find_map(|w| Some((known(w)?, w)))
    }

    /// The sheet as SVG; `known` tells what a word on it is.
    pub fn picture(&self, known: &dyn Fn(&str) -> Option<Word>) -> String {
        let [lo, hi] = self.stand.edge;
        let size = [hi[0] - lo[0], hi[1] - lo[1]];
        let eye = Eye {
            left: lo[0],
            top: hi[1],
            k: LONG / size[0].max(size[1]),
        };
        let mut lines = Lines::default();
        let mut letters = String::new();
        for e in &self.all {
            let ink = match e.number(370) as i64 {
                60.. => "thick",
                30..=59 => "usual",
                _ => "thin",
            };
            match e.kind {
                "LINE" => eye.line(lines.of(kind_of(e), ink), &e.points(), false),
                "LWPOLYLINE" => {
                    let closed = e.number(70) as i64 & 1 == 1;
                    eye.line(lines.of(kind_of(e), ink), &e.points(), closed);
                }
                "CIRCLE" | "ARC" => {
                    let (at, r) = ([e.number(10), e.number(20)], e.number(40));
                    let path = lines.of(kind_of(e), ink);
                    if e.kind == "ARC" {
                        let [from, to] = [50, 51].map(|c| e.number(c).to_radians());
                        eye.arc(path, at, r, from, to);
                    } else {
                        let half = core::f64::consts::PI;
                        eye.arc(path, at, r, 0.0, half);
                        eye.arc(path, at, r, half, 2.0 * half);
                    }
                }
                "HATCH" => {
                    let (rings, rows) = hatch(e);
                    if e.number(70) as i64 == 1 {
                        let kind = if e.layer() == "GLASS" {
                            "glass"
                        } else {
                            "solid"
                        };
                        for ring in &rings {
                            eye.line(lines.of(kind, "thin"), ring, true);
                        }
                    }
                    for row in &rows {
                        eye.line(lines.of("hatch", "thin"), row, false);
                    }
                }
                "TEXT" => {
                    let high = e.number(40);
                    let value = e.text(1).unwrap_or_default();
                    let row = Row {
                        at: e.stands(),
                        down: match e.number(73) as i64 {
                            2 => high / 2.0,
                            3 => high,
                            _ => 0.0,
                        },
                        high,
                        turn: e.number(50),
                        along: match e.number(72) as i64 {
                            1 | 4 => "middle",
                            2 => "end",
                            _ => "",
                        },
                        link: self.link(value, known).filter(|_| e.layer() != "TITLE"),
                    };
                    row.written(&mut letters, &eye, value);
                }
                "MTEXT" => {
                    let high = e.number(40);
                    for (i, value) in paragraph(e).split("\\P").enumerate() {
                        let row = Row {
                            at: e.stands(),
                            down: high * (1.0 + i as f64 * ROW),
                            high,
                            turn: 0.0,
                            along: "",
                            link: self.link(value, known),
                        };
                        row.written(&mut letters, &eye, value);
                    }
                }
                _ => {}
            }
        }
        let [w, h] = size.map(|v| (v * eye.k).round() as i64);
        let mut out = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"sheet\" viewBox=\"0 0 {w} {h}\">\
             <rect class=\"paper\" width=\"{w}\" height=\"{h}\" fill=\"#ffffff\"/>"
        );
        lines.written(&mut out);
        let _ = write!(
            out,
            "<g class=\"words\" fill=\"#1a2226\" font-family=\"Tahoma, Roboto, 'Noto Sans', \
             'DejaVu Sans Condensed', sans-serif\">{letters}</g></svg>"
        );
        out
    }
}

/// What a line is there for.
fn kind_of(e: &Entity) -> &'static str {
    // The circle of an axis is drawn through.
    let through = e.text(6) == Some("Continuous");
    match (e.layer(), line_of(e.layer())) {
        ("HATCH-CUT", _) => "hatch",
        ("DIM", _) => "dim",
        ("FRAME" | "TITLE" | "PAPER", _) => "frame",
        ("TEXT", _) => "note",
        (_, "axis") if !through => "axis",
        (_, "dashed") if !through => "hidden",
        (_, "axis" | "dashed") => "note",
        _ => "body",
    }
}

/// A row of letters: the point it stands by and how far its foot is under that point, how high its
/// capitals are, how it is turned, whether that point is its beginning, its middle or its end,
/// and what it names.
struct Row<'a> {
    at: P2,
    down: f64,
    high: f64,
    turn: f64,
    along: &'static str,
    link: Option<(Word, &'a str)>,
}

impl Row<'_> {
    fn written(&self, out: &mut String, eye: &Eye, value: &str) {
        if value.trim().is_empty() {
            return;
        }
        let (sin, cos) = libm::sincos(self.turn.to_radians());
        let foot = [self.at[0] + sin * self.down, self.at[1] - cos * self.down];
        let [x, y] = eye.at(foot);
        let size = (self.high * eye.k / CAPITAL).round() as i64;
        let room = (wide(value) * self.high * eye.k).round() as i64;
        let _ = write!(
            out,
            "<text x=\"{x}\" y=\"{y}\" font-size=\"{size}\" data-room=\"{room}\""
        );
        if !self.along.is_empty() {
            let _ = write!(out, " text-anchor=\"{}\"", self.along);
        }
        // On a screen `y` goes down, and an angle the other way round.
        let turn = (-self.turn * 100.0).round() / 100.0;
        if turn != 0.0 {
            let _ = write!(out, " transform=\"rotate({turn} {x} {y})\"");
        }
        if let Some((word, name)) = self.link {
            let _ = write!(out, " {}=\"{}\"", word.attribute(), escaped(name));
        }
        let _ = write!(out, ">{}</text>", escaped(value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paper::{Fill, Ink, Paper, Stand, Title};

    fn sheet(name: &str, draw: impl Fn(&mut Paper)) -> String {
        let mut p = Paper::new(10.0).unwrap();
        draw(&mut p);
        let title = Title {
            house: "a house".into(),
            name: name.into(),
            number: "R-04".into(),
            scale: "1:10".into(),
            date: "01.01.2026".into(),
            units: "mm".into(),
        };
        // Its corner is anywhere in the millimetres of the house.
        p.frame([-700.0, 300.0], "A3", &title);
        String::from_utf8(p.bytes().unwrap()).unwrap()
    }

    fn known(w: &str) -> Option<Word> {
        match w {
            "R-04" | "R-08" => Some(Word::Sheet),
            "RA1" => Some(Word::Part),
            _ => None,
        }
    }

    #[test]
    fn a_sheet_says_what_it_is() {
        let of = |name: &str| Sheet::read(&sheet(name, |_| {})).unwrap().head().clone();
        let head = of("The plan of the rafters");
        assert_eq!(head.number, "R-04");
        assert_eq!(head.title, "The plan of the rafters");
        // In two rows, and in Chinese.
        let long = "Joints 11, 12: a splice of a rafter, and a splice of a hip, two channels";
        assert_eq!(of(long).title, long);
        let long = "\u{6905}\u{5b50}".repeat(20);
        assert_eq!(of(&long).title, long);
        assert!(Sheet::read("0\nEOF\n").is_none());
        let text = sheet("a sheet", |_| {});
        let read = Sheet::read(&text).unwrap();
        assert_eq!(read.paper(), ([420.0, 297.0], 10.0));
        assert_eq!(read.format(), "A3");
    }

    /// The words of the block that was before the form of the standard are where they stood in it.
    #[test]
    fn a_sheet_of_an_earlier_run_says_what_it_is() {
        let mut p = Paper::new(10.0).unwrap();
        for [x0, y0, x1, y1] in [
            [0.0, 0.0, 420.0, 297.0],
            [20.0, 5.0, 415.0, 292.0],
            [235.0, 5.0, 415.0, 35.0],
        ] {
            let ring = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|q| q.map(|v| v * 10.0));
            p.path(&ring, true, "FRAME", Ink::Frame);
        }
        for (text, at, high, stand) in [
            ("a house", [237.0, 28.0], 3.5, Stand::Left),
            ("The plan", [237.0, 18.8], 3.5, Stand::Left),
            ("of the rafters", [237.0, 13.2], 3.5, Stand::Left),
            ("mm", [237.0, 6.8], 1.8, Stand::Left),
            ("R-04", [370.0, 26.5], 5.0, Stand::Middle),
            ("4 / 15", [400.0, 27.5], 2.5, Stand::Middle),
            ("1:10", [370.0, 15.5], 3.5, Stand::Middle),
        ] {
            p.text(text, at.map(|v| v * 10.0), high, stand, "TITLE");
        }
        let text = String::from_utf8(p.bytes().unwrap()).unwrap();
        let read = Sheet::read(&text).unwrap();
        assert_eq!(read.head().number, "R-04");
        assert_eq!(read.head().title, "The plan of the rafters");
        assert_eq!((read.format(), read.paper().1), ("A3", 10.0));
    }

    #[test]
    fn a_sheet_is_seen_as_it_is_drawn() {
        let dxf = sheet("a sheet", |p| {
            p.line([0.0, 1000.0], [1000.0, 1000.0], "TIMBER", Ink::Seen);
            p.line([0.0, 900.0], [1000.0, 900.0], "AXIS", Ink::Thin);
            p.circle([500.0, 900.0], 40.0, "AXIS", Ink::Thin);
            p.text("RA1 & <R-08>", [100.0, 1200.0], 2.5, Stand::Left, "TEXT");
            p.text("R-04", [100.0, 1300.0], 2.5, Stand::Middle, "TEXT");
            p.text_along("up", [200.0, 1200.0], 2.5, [0.0, 1.0], Stand::Left);
            p.paragraph(
                &["one".into(), "see R-08".into()],
                [100.0, 2000.0],
                2.5,
                "TEXT",
            );
            p.dim([0.0, 1000.0], [1000.0, 1000.0], [1.0, 0.0], [0.0, 800.0]);
        });
        let read = Sheet::read(&dxf).unwrap();
        let svg = read.picture(&known);
        assert!(svg.contains("viewBox=\"0 0 42000 29700\""), "{svg}");
        // A hundredth of a millimetre of paper is one: 1:10, from the left edge and from above.
        assert!(
            svg.contains("class=\"body usual\" d=\"M7000 22700L17000 22700\""),
            "{svg}"
        );
        assert!(svg.contains("class=\"axis thin\" d=\"M7000 23700L17000 23700\""));
        // Its circle has no dashes.
        assert!(
            svg.contains("M12400 23700A400 400 0 0 0 11600 23700"),
            "{svg}"
        );
        // What a text names is told, but not the number of the sheet itself.
        let text = "x=\"8000\" y=\"20700\" font-size=\"347\"";
        assert!(svg.contains(text), "{svg}");
        assert!(svg.contains(" data-part=\"RA1\">RA1 &amp; &lt;R-08&gt;</text>"));
        assert_eq!(svg.matches("data-sheet=\"R-08\"").count(), 1);
        assert!(!svg.contains("data-sheet=\"R-04\""));
        assert!(
            svg.contains("transform=\"rotate(-90 9000 20700)\">up</text>"),
            "{svg}"
        );
        // The rows of a paragraph, the first with its head at the point.
        assert!(svg.contains("y=\"12950\" font-size=\"347\""), "{svg}");
        assert!(svg.contains("y=\"13367\" font-size=\"347\""), "{svg}");
        // The number of a dimension is there, from its picture.
        assert!(svg.contains(">1000</text>") && svg.contains("class=\"dim thin\""));
        let words = read.words();
        let there = |w: &&str| words.contains(*w);
        assert!(["R-08", "RA1", "1000", "see"].iter().all(there));
        assert!(!there(&"R-0"));
    }

    #[test]
    fn a_hatch_keeps_to_its_ring() {
        let square = [vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]];
        let level = hatched(&square, 0.0, [0.0, 0.5], [0.0, 1.0], &[]);
        assert_eq!(level.len(), 10);
        assert_eq!(level[0], [[0.0, 0.5], [10.0, 0.5]]);
        // Dashes begin where the line of the pattern does, not at the ring.
        let dashed = hatched(&square, 0.0, [-1.0, 5.0], [0.0, 50.0], &[2.0, -1.0]);
        let from: Vec<f64> = dashed.iter().map(|l| l[0][0]).collect();
        assert_eq!(from, [0.0, 2.0, 5.0, 8.0]);
        assert_eq!(dashed[0][1][0], 1.0);
        // A hole stays empty, and a ring that is not convex as well.
        let hole: Vec<P2> = vec![[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]];
        let [outer] = square.clone();
        let two = hatched(&[outer, hole], 0.0, [0.0, 5.0], [0.0, 50.0], &[]);
        assert_eq!(two, [[[0.0, 5.0], [4.0, 5.0]], [[6.0, 5.0], [10.0, 5.0]]]);
        // One that would never end is none.
        assert!(hatched(&square, 0.0, [0.0; 2], [0.0, 1e-5], &[]).is_empty());

        let dxf = sheet("a sheet", |p| {
            let ring = [
                [0.0, 1000.0],
                [300.0, 1000.0],
                [300.0, 1300.0],
                [0.0, 1300.0],
            ];
            p.fill(&ring, Fill::Steel);
            p.fill(&ring, Fill::Solid);
            p.fill(&ring, Fill::Glass);
        });
        let svg = Sheet::read(&dxf).unwrap().picture(&known);
        assert!(
            svg.contains("class=\"solid thin\" d=\"M7000 22700L10000 22700"),
            "{svg}"
        );
        // A pane is light, and under all the rest.
        let pane = svg.find("class=\"glass thin\"").unwrap();
        assert!(
            svg[pane..].contains("fill=\"#dbe6ec\" stroke=\"none\""),
            "{svg}"
        );
        assert!(pane < svg.find("class=\"hatch thin\"").unwrap());
        let hatch = svg.split("class=\"hatch thin\" d=\"").nth(1).unwrap();
        // Two sides of 30 mm at a slant, a line for every millimetre across.
        let lines = hatch.split('"').next().unwrap().matches('M').count();
        assert!((41..=43).contains(&lines), "{lines}");
    }
}
