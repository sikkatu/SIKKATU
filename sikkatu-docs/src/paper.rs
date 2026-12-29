// SPDX-License-Identifier: AGPL-3.0-or-later
//! A sheet of drawings (PR 5.7): a DXF in millimetres of the house, one to one, with the frame
//! and the title block of the paper drawn at the scale of the sheet. The papers and the title block
//! are those of the standard ([`crate::form`]), the scales those of `data/sheets.json`, the layers
//! those of `data/layers.json`, letters, lines and hatches those of `data/drawing_style.json`.
//!
//! A dimension is a real `DIMENSION` with the style `SKT_DIM`, and has its picture in a block
//! too: a program that does not draw dimensions by their style shows the same.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use acadrust::document::CadDocument;
use acadrust::entities::{
    Arc, AttachmentPoint, BoundaryEdge, BoundaryPath, Circle, Dimension, DimensionLinear,
    EntityType, Hatch, HatchPatternLine, Line, LwPolyline, LwVertex, MText, PolylineEdge, Text,
    TextHorizontalAlignment, TextVerticalAlignment,
};
use acadrust::tables::{AppId, BlockRecord, DimStyle, Layer, LineType, LineTypeElement, TextStyle};
use acadrust::types::{Color, DxfVersion, LineWeight, Vector2, Vector3};
use acadrust::xdata::{ExtendedDataRecord, XDataValue};
use acadrust::Handle;
use serde::Deserialize;
use sikkatu_model::lang::{object, ByLang, TextFile};

use crate::form;
use crate::legible::Census;

pub type P2 = [f64; 2];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layers {
    #[allow(dead_code)]
    note: String,
    layers: Vec<LayerRule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LayerRule {
    name: String,
    color: u8,
    line: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SheetsFile {
    #[allow(dead_code)]
    note: String,
    scales: Vec<f64>,
    plot: Vec<(String, Vec<f64>)>,
}

/// The papers of the sheets: what they are and what of them the frame and the title block leave.
pub struct Sheets {
    pub formats_mm: &'static BTreeMap<String, P2>,
    /// From the edge to the frame: on the left, below, on the right and above.
    pub margins_mm: [f64; 4],
    pub scales: Vec<f64>,
    /// The papers and the scales a plot is tried on.
    pub plot: Vec<(String, Vec<f64>)>,
    pub title_mm: P2,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Font {
    style: String,
    file: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Letters {
    pub small: f64,
    pub usual: f64,
    pub head: f64,
    pub title: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DimRule {
    style: String,
    text: f64,
    arrow: f64,
    tick: f64,
    from: f64,
    beyond: f64,
    gap: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Weights {
    frame: i16,
    cut: i16,
    seen: i16,
    thin: i16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hatches {
    concrete: f64,
    steel: f64,
    wood: f64,
    brick: f64,
    foam: f64,
    mortar: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
    #[allow(dead_code)]
    note: String,
    font: Font,
    pub letters_mm: Letters,
    dim: DimRule,
    weights: Weights,
    axis_mm: Vec<f64>,
    dashed_mm: Vec<f64>,
    hatch_mm: Hatches,
}

impl Style {
    /// How high the numbers of the sizes are.
    pub fn dim_mm(&self) -> f64 {
        self.dim.text
    }

    /// How far over the line of a size the middle of its number is.
    pub fn over_mm(&self) -> f64 {
        self.dim.over()
    }

    /// So far from what is measured the lines begin that come to that line.
    pub fn from_mm(&self) -> f64 {
        self.dim.from
    }

    /// How far these go on beyond it, and how long the slanted strokes at its ends are.
    pub fn beyond_mm(&self) -> f64 {
        self.dim.beyond
    }

    pub fn tick_mm(&self) -> f64 {
        self.dim.tick
    }

    /// How far such a stroke goes to each side of its place, along the line and across it.
    pub fn stroke_mm(&self) -> f64 {
        self.dim.tick * core::f64::consts::FRAC_1_SQRT_2
    }
}

impl DimRule {
    fn over(&self) -> f64 {
        self.gap + self.text / 2.0 + 0.2
    }
}

/// Where the number of a size stands: its middle, along the line from its first point and so far
/// over it; and how far the line goes on beyond its two ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Number {
    pub along: f64,
    pub up: f64,
    pub beyond: [f64; 2],
}

pub fn sheets() -> &'static Sheets {
    static S: OnceLock<Sheets> = OnceLock::new();
    S.get_or_init(|| {
        let own: SheetsFile = serde_json::from_str(include_str!("../../data/sheets.json"))
            .expect("data/sheets.json holds the scales of the sheets");
        Sheets {
            formats_mm: form::papers(),
            margins_mm: form::margins(),
            scales: own.scales,
            plot: own.plot,
            title_mm: form::size(),
        }
    })
}

pub fn style() -> &'static Style {
    static S: OnceLock<Style> = OnceLock::new();
    S.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/drawing_style.json"))
            .expect("data/drawing_style.json holds the look of the drawings")
    })
}

fn layers() -> &'static Layers {
    static S: OnceLock<Layers> = OnceLock::new();
    S.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/layers.json"))
            .expect("data/layers.json holds the layers of the drawings")
    })
}

/// How the lines of a layer are drawn: `axis`, `dashed`, or through.
pub(crate) fn line_of(layer: &str) -> &'static str {
    let all = &layers().layers;
    let own = all.iter().find(|l| l.name == layer);
    own.map_or("", |l| l.line.as_str())
}

/// How thick a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Frame,
    Cut,
    Seen,
    Thin,
}

impl Ink {
    fn weight(self) -> LineWeight {
        let w = &style().weights;
        LineWeight::Value(match self {
            Ink::Frame => w.frame,
            Ink::Cut => w.cut,
            Ink::Seen => w.seen,
            Ink::Thin => w.thin,
        })
    }
}

/// What is hatched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// A wall of brick or of blocks.
    Brick,
    Concrete,
    /// What keeps the warmth in.
    Foam,
    /// The panes of a window from outside: light, on a layer of their own.
    Glass,
    /// A screed or a mortar.
    Mortar,
    /// Thin steel is filled.
    Solid,
    Steel,
    Wood,
}

/// Where a text stands by its point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    Left,
    Middle,
    Right,
}

/// A note with its leader: what it points at, what stands over its line and under it.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub at: P2,
    /// How much higher than that its line stands where it can, millimetres of paper.
    pub up: f64,
    pub over: String,
    pub under: String,
}

/// The box that one end of the line of a cut stands in at the scale 1:`k`: where it is, which way
/// it goes out and which way it looks ([`Paper::cut_mark`]).
pub fn cut_box(k: f64, end: (P2, P2, P2), name: &str) -> [f64; 4] {
    cut_name(k, end, name).2
}

/// Where the name of a cut stands, and the box of all that is at that end of its line.
fn cut_name(k: f64, end: (P2, P2, P2), name: &str) -> (P2, Stand, [f64; 4]) {
    let (foot, stand, _, all) = cut_told(k, end, name, "");
    (foot, stand, all)
}

/// The same with the number of the sheet the cut is on beside its name: where that begins too.
fn cut_told(
    k: f64,
    (at, out, looks): (P2, P2, P2),
    name: &str,
    sheet: &str,
) -> (P2, Stand, P2, [f64; 4]) {
    let (a, b) = (plus(at, out, 1.0 * k), plus(at, out, 6.0 * k));
    let head = plus(plus(b, out, -k), looks, 5.0 * k);
    let foot = plus(plus(head, looks, 0.8 * k), out, -0.5 * k);
    let stand = match (looks[0] > 0.1, looks[0] < -0.1) {
        (true, _) => Stand::Left,
        (_, true) => Stand::Right,
        _ => Stand::Middle,
    };
    let foot = if looks[1] < -0.1 {
        plus(foot, [0.0, -3.0], k)
    } else {
        foot
    };
    let long = wide(name) * CUT_NAME_MM * k;
    let left = match stand {
        Stand::Left => foot[0],
        Stand::Middle => foot[0] - long / 2.0,
        Stand::Right => foot[0] - long,
    };
    // The number goes on where the arrow points: beside the name, over it or under it.
    let (wide, high) = (wide(sheet) * SHEET_NAME_MM * k, SHEET_NAME_MM * k);
    let beside = match stand {
        Stand::Left => [left + long + k, foot[1]],
        Stand::Right => [left - k - wide, foot[1]],
        Stand::Middle if looks[1] > 0.0 => {
            [foot[0] - wide / 2.0, foot[1] + (CUT_NAME_MM + 1.0) * k]
        }
        Stand::Middle => [foot[0] - wide / 2.0, foot[1] - k - high],
    };
    let mut all = vec![
        a,
        b,
        head,
        [left, foot[1]],
        [left + long, foot[1] + CUT_NAME_MM * k],
    ];
    if !sheet.is_empty() {
        all.extend([beside, [beside[0] + wide, beside[1] + high]]);
    }
    let of = |c: usize, f: fn(f64, f64) -> f64, from: f64| all.iter().map(|p| p[c]).fold(from, f);
    let all = [
        of(0, f64::min, f64::MAX),
        of(1, f64::min, f64::MAX),
        of(0, f64::max, f64::MIN),
        of(1, f64::max, f64::MIN),
    ];
    (foot, stand, beside, all)
}

/// The box such an end stands in with the number of a sheet.
pub fn cut_box_on(k: f64, end: (P2, P2, P2), name: &str, sheet: &str) -> [f64; 4] {
    cut_told(k, end, name, sheet).3
}

/// How far from the middle of the circle of an axis its line ends, millimetres of paper: the
/// rest is drawn with the circle.
pub const BUBBLE_END: f64 = 8.0;

/// The letters of the names of the cuts.
const CUT_NAME_MM: f64 = 3.5;
/// How high the number of a sheet beside such a name is.
const SHEET_NAME_MM: f64 = 2.0;

/// From line to line of a note, by the height of its letters.
const NOTE_STEP: f64 = 1.5;

/// From the line of a note down to that of the next one at the least, millimetres of paper: the
/// rows under the one and those over the other.
pub fn note_gap(one: &Note, next: &Note) -> f64 {
    let step = style().letters_mm.usual * NOTE_STEP;
    let rows = |t: &str| t.lines().count() as f64;
    rows(&one.under) * step + rows(&next.over) * step + 1.6
}

/// The notes from the upper one down, each with the height its line stands at: as near to what
/// it points at as it can without covering another one.
pub fn note_places(notes: &[Note], scale: f64) -> Vec<(&Note, f64)> {
    let line = |n: &Note| n.at[1] + n.up * scale;
    let mut all: Vec<&Note> = notes.iter().collect();
    all.sort_by(|a, b| {
        line(b)
            .total_cmp(&line(a))
            .then(a.at[0].total_cmp(&b.at[0]))
    });
    let mut shift = vec![0.0];
    for w in all.windows(2) {
        shift.push(shift[shift.len() - 1] + note_gap(w[0], w[1]) * scale);
    }
    let places: Vec<f64> = all.iter().zip(&shift).map(|(n, s)| -line(n) - s).collect();
    let places = in_turn(&places);
    let places: Vec<f64> = places.iter().zip(&shift).map(|(y, s)| -y - s).collect();
    all.into_iter().zip(places).collect()
}

/// Places none of which is less than the one before it, as near to these as can be: those that
/// are not in turn go to the middle of theirs.
fn in_turn(at: &[f64]) -> Vec<f64> {
    let mut pools: Vec<(f64, usize)> = Vec::new();
    for v in at {
        pools.push((*v, 1));
        while pools.len() > 1 && pools[pools.len() - 2].0 > pools[pools.len() - 1].0 {
            let (b, m) = pools.pop().unwrap_or_default();
            let (a, n) = pools.pop().unwrap_or_default();
            pools.push(((a * n as f64 + b * m as f64) / (n + m) as f64, n + m));
        }
    }
    pools.into_iter().flat_map(|(v, n)| vec![v; n]).collect()
}

/// How high a column of notes goes, and how low.
pub fn note_reach(notes: &[Note], scale: f64) -> Option<P2> {
    let step = style().letters_mm.usual * NOTE_STEP;
    let rows = |t: &str| t.lines().count() as f64;
    let all = note_places(notes, scale);
    let ((first, top), (last, low)) = (all.first()?, all.last()?);
    Some([
        top + (rows(&first.over) * step + 0.8) * scale,
        low - (rows(&last.under) * step + 0.8) * scale,
    ])
}

/// What the title block says.
#[derive(Clone, Debug, PartialEq)]
pub struct Title {
    /// The title of the project.
    pub house: String,
    pub name: String,
    pub number: String,
    /// `1:50`; empty where the drawings of the sheet have scales of their own.
    pub scale: String,
    /// The day of the model, `29.12.2026`.
    pub date: String,
    /// What the numbers of the sheet are in.
    pub units: String,
}

/// What every title block says of a house.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Block {
    building: String,
    stage: String,
}

fn block() -> &'static Block {
    static B: ByLang<Block> = ByLang::new();
    object(TextFile::Texts, "title_block", &B)
}

/// The month and the year of a day, as a title block has them beside a name: `12.26`.
fn month(date: &str) -> String {
    let parts: Vec<&str> = date.split('.').collect();
    match parts[..] {
        [_, m, y] if y.len() == 4 => format!("{m}.{}", &y[2..]),
        _ => date.to_string(),
    }
}

/// The application of what the texts of a drawing say to programs.
const APP: &str = "SKT";
/// From a height to the shelf of a low mark over it, millimetres of paper.
const LOW_MM: f64 = 2.5;
/// Who has drawn the sheet.
const MAKER: &str = "Sikkatu";
/// How much room the name of the format has under the frame, millimetres of paper.
const UNDER_MM: f64 = 50.0;
const LT_AXIS: &str = "SKT_DASHDOT";
const LT_DASHED: &str = "SKT_DASHED";
/// `$INSUNITS` of millimetres.
const INSUNITS_MM: i16 = 4;

fn r2(v: f64) -> f64 {
    let v = (v * 100.0).round() / 100.0;
    // No zero below zero.
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

fn v3(p: P2) -> Vector3 {
    Vector3::new(r2(p[0]), r2(p[1]), 0.0)
}

pub fn plus(a: P2, b: P2, k: f64) -> P2 {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}

pub fn far(a: P2, b: P2) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    (d[0] * d[0] + d[1] * d[1]).sqrt()
}

/// From one line of the name of a drawing to the next, by the height of its letters.
pub const TITLE_ROW: f64 = 1.6;

/// A space no line breaks at: it stands between a number and what it counts.
const NO_BREAK: char = '\u{a0}';

/// How wide letters are, in hundredths of the height of a capital: those from the space to `~`, from
/// the space no line breaks at to `\u{ff}`, the Russian ones from the first to the last, and the Thai
/// ones with their marks, which take no room. SikkatuCAD draws and prints with these fonts, DejaVu
/// Sans and Noto Sans Thai, and next to no letter of Tahoma, which other programs take, is wider.
const LATIN: [u8; 95] = [
    44, 55, 63, 115, 87, 130, 107, 38, 54, 54, 69, 115, 44, 49, 44, 46, 87, 87, 87, 87, 87, 87, 87,
    87, 87, 87, 46, 46, 115, 115, 115, 73, 137, 94, 94, 96, 106, 87, 79, 106, 103, 40, 40, 90, 76,
    118, 103, 108, 83, 108, 95, 87, 84, 100, 94, 136, 94, 84, 94, 54, 46, 54, 115, 69, 69, 84, 87,
    75, 87, 84, 48, 87, 87, 38, 38, 79, 38, 134, 87, 84, 87, 87, 56, 71, 54, 87, 81, 112, 81, 81,
    72, 87, 46, 87, 115,
];
const ACCENTS: [u8; 96] = [
    44, 55, 87, 87, 87, 87, 46, 69, 69, 137, 65, 84, 115, 49, 137, 69, 69, 115, 55, 55, 69, 87, 87,
    44, 69, 55, 65, 84, 133, 133, 133, 73, 94, 94, 94, 94, 94, 94, 134, 96, 87, 87, 87, 87, 40, 40,
    40, 40, 106, 103, 108, 108, 108, 108, 108, 115, 108, 100, 100, 100, 100, 84, 83, 86, 84, 84,
    84, 84, 84, 84, 135, 75, 84, 84, 84, 84, 38, 38, 38, 38, 84, 87, 84, 84, 84, 84, 84, 115, 84,
    87, 87, 87, 87, 81, 87, 81,
];
const RUSSIAN: [u8; 64] = [
    94, 94, 94, 84, 107, 87, 148, 88, 103, 103, 97, 103, 118, 103, 108, 103, 83, 96, 84, 84, 118,
    94, 106, 94, 147, 150, 114, 121, 94, 96, 148, 95, 84, 85, 81, 72, 95, 84, 124, 73, 89, 89, 83,
    88, 103, 90, 84, 90, 87, 75, 80, 81, 117, 81, 93, 81, 126, 129, 97, 108, 81, 75, 115, 83,
];
const THAI: [u8; 91] = [
    82, 75, 75, 84, 85, 82, 74, 73, 83, 75, 76, 124, 125, 83, 83, 75, 86, 124, 125, 84, 87, 83, 84,
    75, 84, 83, 83, 89, 89, 95, 94, 83, 84, 81, 67, 83, 78, 83, 67, 86, 88, 78, 81, 92, 79, 77, 71,
    46, 0, 56, 56, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 80, 40, 78, 42, 40, 42, 56, 82, 0, 0, 0, 0, 0,
    0, 0, 0, 82, 78, 75, 84, 77, 74, 74, 71, 99, 78, 69, 105, 120,
];

/// How wide a text is, by the height of its capitals.
pub fn wide(text: &str) -> f64 {
    let hundredths = |c: char| -> u32 {
        let at = |from: char, of: &[u8]| u32::from(of[(c as u32 - from as u32) as usize]);
        match c {
            ' '..='~' => at(' ', &LATIN),
            NO_BREAK..='\u{ff}' => at(NO_BREAK, &ACCENTS),
            '\u{410}'..='\u{44f}' => at('\u{410}', &RUSSIAN),
            '\u{e01}'..='\u{e5b}' => at('\u{e01}', &THAI),
            '\u{2192}' | '\u{2212}' | '\u{2264}' | '\u{2265}' => 115,
            '\u{2014}' | '\u{2026}' | '\u{2116}' => 143,
            c if (c as u32) >= 0x2e80 => 140,
            c if c.is_uppercase() => 108,
            _ => 87,
        }
    };
    f64::from(text.chars().map(hundredths).sum::<u32>()) / 100.0
}

/// Whether `c` is a letter of Chinese or a mark between them.
fn is_han(c: char) -> bool {
    c as u32 >= 0x2e80
}

/// The marks of Chinese no line begins with, and those none ends with.
const CLOSING: &str = "\u{3001}\u{3002}\u{3009}\u{300b}\u{300d}\u{300f}\u{3011}\u{3015}\u{ff01}\u{ff05}\u{ff09}\u{ff0c}\u{ff0e}\u{ff1a}\u{ff1b}\u{ff1f}";
const OPENING: &str = "\u{3008}\u{300a}\u{300c}\u{300e}\u{3010}\u{3014}\u{ff08}";

/// A word in the pieces a line may end between. Thai and Chinese have no spaces between words: a
/// Chinese one is parted anywhere, a Thai one only where it is wider than `room`, and what Thai
/// writes over, under, before and after a letter stays with it. Other words stay whole.
fn pieces(word: &str, room: f64) -> Vec<String> {
    let han = word.chars().any(is_han);
    if !han && wide(word) <= room {
        return vec![word.to_string()];
    }
    let before = |c: char| ('\u{e40}'..='\u{e44}').contains(&c);
    let mut parts: Vec<String> = Vec::new();
    for c in word.chars() {
        let last = parts.last().and_then(|p| p.chars().last());
        let begins = ('\u{e01}'..='\u{e2e}').contains(&c)
            || before(c)
            || is_han(c) && !CLOSING.contains(c)
            || last.is_some_and(is_han) && c.is_alphanumeric();
        let held = last.is_some_and(|l| before(l) || OPENING.contains(l));
        match parts.last_mut() {
            Some(p) if held || !begins => p.push(c),
            _ => parts.push(c.to_string()),
        }
    }
    if han {
        return parts;
    }
    let mut out: Vec<String> = Vec::new();
    for p in parts {
        match out.last_mut() {
            Some(o) if wide(o) + wide(&p) <= room => o.push_str(&p),
            _ => out.push(p),
        }
    }
    out
}

/// The units no line parts from the number before them.
const UNITS: [&str; 14] = [
    "mm",
    "m",
    "kg",
    "kN",
    "kPa",
    "%",
    "\u{43c}\u{43c}",
    "\u{43c}",
    "\u{43a}\u{433}",
    "\u{43a}\u{41d}",
    "\u{43a}\u{41f}\u{430}",
    "\u{e21}\u{e21}",
    "\u{e21}",
    "\u{e01}\u{e01}",
];

/// `text` with a space no line breaks at between every number and its unit.
fn with_units(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut all = text.split(' ').peekable();
    while let Some(word) = all.next() {
        out.push_str(word);
        let Some(next) = all.peek() else { break };
        let own = |c: &char| (c.is_alphabetic() || *c == '%') && !is_han(*c);
        let unit: String = next.chars().take_while(own).collect();
        let number = word.ends_with(|c: char| c.is_ascii_digit());
        let kept = number && UNITS.contains(&unit.as_str());
        out.push(if kept { NO_BREAK } else { ' ' });
    }
    out
}

/// The words of a text, parted by its spaces.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let all = text.split(|c: char| c.is_whitespace() && c != NO_BREAK);
    all.filter(|w| !w.is_empty())
}

/// A text in lines no wider than `room` heights of its capitals.
pub fn lines(text: &str, room: f64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in words(&with_units(text)) {
        for (i, piece) in pieces(word, room).iter().enumerate() {
            let space = if line.is_empty() || i > 0 { "" } else { " " };
            if !line.is_empty() && wide(&line) + wide(space) + wide(piece) > room {
                out.push(std::mem::take(&mut line));
                line.push_str(piece);
            } else {
                line.push_str(space);
                line.push_str(piece);
            }
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// How wide a column of a table is at least for a text in it, by the height of its capitals: as
/// its longest word. A Thai one is parted when it is longer than most words are.
pub fn longest(text: &str) -> f64 {
    const MOST: f64 = 8.0;
    let text = with_units(text);
    let all = words(&text).flat_map(|w| pieces(w, MOST));
    all.map(|w| wide(&w)).fold(0.0, f64::max)
}

/// The room on a drawing that is taken by words, and the lines words keep off where they can: a
/// new one finds a place beside them.
#[derive(Clone, Default)]
pub struct Taken {
    boxes: Vec<[f64; 4]>,
    lines: Vec<[P2; 2]>,
    /// Those of them that go from a word to what it is of.
    leads: Vec<[P2; 2]>,
    /// Lines that are broken off beside a word: it keeps off them where it can, no more.
    soft: Vec<[P2; 2]>,
}

impl Taken {
    /// The boxes along a text `long` from `at` along `way`, `high` to its left.
    pub fn along(at: P2, way: P2, long: f64, high: f64) -> Vec<[f64; 4]> {
        let up = [-way[1], way[0]];
        let n = (long / high.max(1e-6)).ceil().max(1.0);
        let one = |i: usize| {
            let a = plus(at, way, long * i as f64 / n);
            let b = plus(at, way, long * (i + 1) as f64 / n);
            let all = [a, b, plus(a, up, high), plus(b, up, high)];
            let of = |k: usize, f: fn(f64, f64) -> f64, from: f64| {
                all.iter().map(|p| p[k]).fold(from, f)
            };
            [
                of(0, f64::min, f64::MAX),
                of(1, f64::min, f64::MAX),
                of(0, f64::max, f64::MIN),
                of(1, f64::max, f64::MIN),
            ]
        };
        (0..n as usize).map(one).collect()
    }

    fn free(&self, new: &[[f64; 4]]) -> bool {
        let apart = |a: &[f64; 4], b: &[f64; 4]| {
            a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1]
        };
        new.iter().all(|n| self.boxes.iter().all(|b| apart(n, b)))
    }

    /// How many of these boxes stand on what is taken, or on a line.
    pub fn covered(&self, boxes: &[[f64; 4]]) -> usize {
        let on = |b: &&[f64; 4]| self.under(b) != (false, 0);
        boxes.iter().filter(on).count()
    }

    /// Whether a box stands on what is taken, and on how many lines.
    pub fn under(&self, b: &[f64; 4]) -> (bool, usize) {
        let (long, high) = (b[2] - b[0], b[3] - b[1]);
        let lines = self.crossed(([b[0], b[1]], [1.0, 0.0]), long, high);
        (!self.free(&[*b]), lines)
    }

    /// How many of those lines go on through the box when all is drawn.
    pub fn through(&self, b: &[f64; 4]) -> usize {
        let (long, high) = (b[2] - b[0], b[3] - b[1]);
        crossed(&self.lines, ([b[0], b[1]], [1.0, 0.0]), long, high)
    }

    /// A line from a word to what it is of.
    pub fn lead(&mut self, from: P2, to: P2) {
        self.line(from, to);
        self.leads.push([from, to]);
    }

    /// Whether a line from what a word is of to that word goes through another one, or through
    /// another such line. What stands at its beginning is not in its way.
    pub fn struck(&self, [a, b]: [P2; 2]) -> bool {
        let there = |o: &[f64; 4]| (0..2).all(|c| o[c] <= a[c] && a[c] <= o[c + 2]);
        let side = |[p, q]: [P2; 2], r: P2| {
            (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]) > 0.0
        };
        let apart = |[p, q]: [P2; 2], [r, s]: [P2; 2]| side([p, q], r) == side([p, q], s);
        let crosses = |l: &[P2; 2]| !apart(*l, [a, b]) && !apart([a, b], *l);
        let mut words = self.boxes.iter().filter(|o| !there(o));
        words.any(|o| strikes([a, b], o)) || self.leads.iter().any(crosses)
    }

    /// Takes the room of a box whatever is there.
    pub fn take(&mut self, lo: P2, hi: P2) {
        self.boxes.push([lo[0], lo[1], hi[0], hi[1]]);
    }

    /// The same for a while: what is told gives it back ([`Taken::release`]).
    pub fn hold(&mut self, lo: P2, hi: P2) -> usize {
        self.take(lo, hi);
        self.boxes.len() - 1
    }

    /// Leaves the room of such a box free again.
    pub fn release(&mut self, held: usize) {
        if let Some(b) = self.boxes.get_mut(held) {
            *b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        }
    }

    /// Leaves words no room beyond a box.
    pub fn within(&mut self, lo: P2, hi: P2) {
        const FAR: f64 = f64::MAX;
        self.boxes.extend([
            [-FAR, -FAR, lo[0], FAR],
            [hi[0], -FAR, FAR, FAR],
            [-FAR, -FAR, FAR, lo[1]],
            [-FAR, hi[1], FAR, FAR],
        ]);
    }

    /// A line of the drawing.
    pub fn line(&mut self, a: P2, b: P2) {
        self.lines.push([a, b]);
    }

    /// One that is broken off beside a word.
    pub fn soft(&mut self, a: P2, b: P2) {
        self.soft.push([a, b]);
    }

    /// How many of the lines go through a text `long` from `at` along `way`, `high` to its left.
    fn crossed(&self, at: (P2, P2), long: f64, high: f64) -> usize {
        crossed(&self.lines, at, long, high) + crossed(&self.soft, at, long, high)
    }

    /// The first of the places for a text `long` and `high` where nothing is at all.
    pub fn clear(&mut self, places: &[(P2, P2)], long: f64, high: f64) -> Option<(P2, P2)> {
        let own = places.iter().find(|p| {
            self.free(&Taken::along(p.0, p.1, long, high)) && self.crossed(**p, long, high) == 0
        });
        own.copied()
    }

    /// Those of the places for a text `long` and `high`, with so much air round it, where nothing
    /// stands and no line goes through that does not make way for a word.
    pub fn open(&self, places: &[(P2, P2)], [long, high]: P2, air: f64) -> Vec<(P2, P2)> {
        let clear = |(at, way): &&(P2, P2)| {
            let up = [-way[1], way[0]];
            let from = [0, 1].map(|c| at[c] - (way[c] + up[c]) * air);
            let (long, high) = (long + 2.0 * air, high + 2.0 * air);
            let free = self.free(&Taken::along(from, *way, long, high));
            free && crossed(&self.lines, (from, *way), long, high) == 0
        };
        places.iter().filter(clear).copied().collect()
    }

    /// What of all that is in a box: whoever looks for a place there asks about nothing else.
    pub fn about(&self, b: &[f64; 4]) -> Taken {
        let meets = |o: &&[f64; 4]| o[0] < b[2] && b[0] < o[2] && o[1] < b[3] && b[1] < o[3];
        let boxes = self.boxes.iter().filter(meets).copied().collect();
        let within = |[p, q]: &&[P2; 2]| {
            let own = [
                p[0].min(q[0]),
                p[1].min(q[1]),
                p[0].max(q[0]),
                p[1].max(q[1]),
            ];
            own[0] <= b[2] && b[0] <= own[2] && own[1] <= b[3] && b[1] <= own[3]
        };
        let lines = self.lines.iter().filter(within).copied().collect();
        let leads = self.leads.iter().filter(within).copied().collect();
        let soft = self.soft.iter().filter(within).copied().collect();
        Taken {
            boxes,
            lines,
            leads,
            soft,
        }
    }

    /// How many lines go beside this one, along X or along Y as it does, nearer than `near`.
    pub fn beside(&self, [a, b]: [P2; 2], near: f64) -> usize {
        let k = usize::from((b[1] - a[1]).abs() > (b[0] - a[0]).abs());
        let own = [a[k].min(b[k]), a[k].max(b[k])];
        let like = |[c, d]: &&[P2; 2]| {
            let long = c[k].max(d[k]).min(own[1]) - c[k].min(d[k]).max(own[0]);
            let level = (c[1 - k] - d[1 - k]).abs() < 1.0;
            level && long > near && (c[1 - k] - a[1 - k]).abs() < near
        };
        self.lines.iter().chain(&self.soft).filter(like).count()
    }

    /// Where something drawn goes through the stripe between `low` and `high` over a line along
    /// `way` through `on`, by from where to where along that way; `soft`: the lines that make way
    /// for a word among it.
    pub fn across(&self, way: P2, on: P2, stripe: [f64; 2], soft: bool) -> Vec<[f64; 2]> {
        let [low, high] = stripe;
        let up = over(way);
        let of = |p: P2| {
            let d = [p[0] - on[0], p[1] - on[1]];
            [p[0] * way[0] + p[1] * way[1], d[0] * up[0] + d[1] * up[1]]
        };
        let part = |[a, b]: [P2; 2]| {
            let ([u, v], [s, t]) = (of(a), of(b));
            let (mut from, mut to) = (0.0f64, 1.0f64);
            if (t - v).abs() < 1e-9 {
                if v <= low || v >= high {
                    return None;
                }
            } else {
                let ends = [(low - v) / (t - v), (high - v) / (t - v)];
                from = from.max(ends[0].min(ends[1]));
                to = to.min(ends[0].max(ends[1]));
            }
            let [a, b] = [from, to].map(|k| u + (s - u) * k);
            (from < to).then_some([a.min(b), a.max(b)])
        };
        let lines = self.lines.iter().chain(self.soft.iter().filter(|_| soft));
        let lines = lines.filter_map(|l| part(*l));
        let boxes = self.boxes.iter().filter_map(|b| {
            let all = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]].map(of);
            let of = |k: usize, f: fn(f64, f64) -> f64, from: f64| {
                all.iter().map(|p| p[k]).fold(from, f)
            };
            let [from, to] = [of(0, f64::min, f64::MAX), of(0, f64::max, f64::MIN)];
            let there = of(1, f64::min, f64::MAX) < high && low < of(1, f64::max, f64::MIN);
            there.then_some([from, to])
        });
        lines.chain(boxes).collect()
    }

    /// Whether other words leave one of the places for a text `long` and `high` free.
    pub fn is_free(&self, places: &[(P2, P2)], long: f64, high: f64) -> bool {
        let one = |p: &(P2, P2)| self.free(&Taken::along(p.0, p.1, long, high));
        places.iter().any(one)
    }

    /// The same with so much air round the text.
    pub fn airy(&mut self, places: &[(P2, P2)], [long, high]: P2, air: f64) -> Option<(P2, P2)> {
        let off = |(at, way): &(P2, P2), by: f64| {
            let up = [-way[1], way[0]];
            ([0, 1].map(|c| at[c] + (way[c] + up[c]) * by), *way)
        };
        let wider: Vec<(P2, P2)> = places.iter().map(|p| off(p, -air)).collect();
        let best = self.first(&wider, long + 2.0 * air, high + 2.0 * air)?;
        Some(off(&best, air))
    }

    /// The best of the places for a text `long` and `high`, the first of those that are alike:
    /// off other words, then off as many lines as there are. Where it begins and its way.
    pub fn first(&mut self, places: &[(P2, P2)], long: f64, high: f64) -> Option<(P2, P2)> {
        let of = |p: &(P2, P2)| Taken::along(p.0, p.1, long, high);
        let bad = |p: &&(P2, P2)| (!self.free(&of(p)), self.crossed(**p, long, high));
        let best = *places.iter().min_by_key(bad)?;
        self.boxes.extend(of(&best));
        Some(best)
    }
}

/// How many of the lines go through a text `long` from `at` along `way`, `high` to its left.
fn crossed(lines: &[[P2; 2]], (at, way): (P2, P2), long: f64, high: f64) -> usize {
    let own = |p: P2| {
        let d = [p[0] - at[0], p[1] - at[1]];
        [d[0] * way[0] + d[1] * way[1], d[1] * way[0] - d[0] * way[1]]
    };
    let through = |[a, b]: &[P2; 2]| {
        let (a, b) = (own(*a), own(*b));
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for (k, most) in [(0, long), (1, high)] {
            let d = b[k] - a[k];
            if d.abs() < 1e-9 {
                if a[k] <= 0.0 || a[k] >= most {
                    return false;
                }
                continue;
            }
            let (s, t) = (-a[k] / d, (most - a[k]) / d);
            from = from.max(s.min(t));
            to = to.min(s.max(t));
        }
        from < to
    };
    // Most lines are far from it: those are told by the box round it.
    let corners = [[0.0, 0.0], [long, 0.0], [long, high], [0.0, high]];
    let corners = corners.map(|[u, v]| {
        [
            at[0] + way[0] * u - way[1] * v,
            at[1] + way[1] * u + way[0] * v,
        ]
    });
    let ends = |c: usize| {
        let of = corners.map(|q| q[c]);
        [
            of.iter().copied().fold(f64::MAX, f64::min) - 1e-6,
            of.iter().copied().fold(f64::MIN, f64::max) + 1e-6,
        ]
    };
    let [[x0, x1], [y0, y1]] = [ends(0), ends(1)];
    let near = |[a, b]: &&[P2; 2]| {
        let off =
            |c: usize, low: f64, high: f64| a[c] < low && b[c] < low || a[c] > high && b[c] > high;
        !off(0, x0, x1) && !off(1, y0, y1)
    };
    lines.iter().filter(near).filter(|l| through(l)).count()
}

/// Where the number of a dimension stands: in the middle of its line, so many rows over that,
/// or beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Over(u8),
    Before,
    After,
}

impl Spot {
    /// Where the middle of a number `room` wide is along a line `long`, and how far over that,
    /// at the scale; `down`: those that go off the line go under it.
    fn place(self, long: f64, room: f64, scale: f64, down: bool) -> P2 {
        let s = &style().dim;
        let beside = room + s.tick * scale * 0.5;
        let (row, at) = match self {
            Spot::Before => (0, -beside / 2.0),
            Spot::After => (0, long + beside / 2.0),
            Spot::Over(row) => (row, long / 2.0),
        };
        let first = s.over();
        let over = match (row, down) {
            (1.., true) => -first - f64::from(row - 1) * (s.text + 1.0),
            _ => first + f64::from(row) * (s.text + 1.0),
        };
        [at, over * scale]
    }
}

/// How wide the number of a dimension is with its gaps, at the scale.
pub(crate) fn room_of(long: f64, scale: f64) -> f64 {
    (wide(&format!("{}", long.round() as i64)) * style().dim.text + 1.0) * scale
}

/// Where the numbers of a row of dimensions stand, by how long each of them is: one that is too
/// long for its place stands beside the row at its ends, and inside it over the line, as low as
/// it is clear of the others there.
fn spots(long: &[f64], scale: f64) -> Vec<Spot> {
    spots_off(long, scale, &[])
}

/// The same where other words stand in the first of the rows such numbers go to, from and to so
/// far along the line.
fn spots_off(long: &[f64], scale: f64, words: &[[f64; 2]]) -> Vec<Spot> {
    let text = style().dim.text;
    let last = long.len().saturating_sub(1);
    // How far the numbers of each row over the line go already.
    let mut taken: Vec<f64> = Vec::new();
    let mut from = 0.0;
    let one = |(i, v): (usize, &f64)| {
        let need = (wide(&format!("{}", v.round() as i64)) * text + 0.6) * scale;
        let mid = from + v / 2.0;
        from += v;
        if *v >= need {
            return Spot::Over(0);
        }
        if i == last {
            return Spot::After;
        }
        if i == 0 {
            return Spot::Before;
        }
        let [lo, hi] = [mid - need / 2.0, mid + need / 2.0];
        let off = words.iter().all(|[a, b]| hi <= *a || *b <= lo);
        let clear = |(row, to): (usize, &f64)| *to <= lo && (row > 0 || off);
        let next = taken.len().max(usize::from(!off));
        let row = taken.iter().enumerate().position(clear).unwrap_or(next);
        taken.resize(taken.len().max(row + 1), 0.0);
        taken[row] = hi;
        Spot::Over(row as u8 + 1)
    };
    long.iter().enumerate().map(one).collect()
}

/// The boxes the numbers of a row of dimensions stand in, at the scale; `down`: the short ones
/// go under the line; `before`: how wide a text there is before the number of each.
pub fn number_boxes(
    points: &[P2],
    way: P2,
    on: P2,
    k: f64,
    (down, before): (bool, &[f64]),
) -> Vec<[f64; 4]> {
    boxes_off(points, way, on, k, (down, before, &[]))
}

/// The same with other words where those under the line begin, see [`spots_off`].
fn boxes_off(
    points: &[P2],
    way: P2,
    on: P2,
    k: f64,
    (down, before, words): (bool, &[f64], &[[f64; 2]]),
) -> Vec<[f64; 4]> {
    let up = over(way);
    let of = |p: P2, w: P2| p[0] * w[0] + p[1] * w[1];
    let points = in_order(points, way);
    let long: Vec<f64> = points
        .windows(2)
        .map(|w| of(w[1], way) - of(w[0], way))
        .collect();
    let half = style().dim.text * k / 2.0;
    let one = |(i, spot): (usize, Spot)| {
        let room = room_of(long[i], k);
        let [at, raise] = spot.place(long[i], room, k, down);
        let foot = plus(points[i], up, of(on, up) - of(points[i], up));
        let mid = plus(plus(foot, way, at), up, raise);
        // With the text before it, both in the middle.
        let room = room + before.get(i).copied().unwrap_or(0.0);
        let [x, y] = [0, 1].map(|c| (way[c] * room / 2.0).abs() + (up[c] * half).abs());
        [mid[0] - x, mid[1] - y, mid[0] + x, mid[1] + y]
    };
    let all = spots_off(&long, k, words).into_iter().enumerate();
    all.map(one).collect()
}

/// Whether a line goes through a box.
pub fn strikes([a, b]: [P2; 2], own: &[f64; 4]) -> bool {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for c in 0..2 {
        let (d, lo, hi) = (b[c] - a[c], own[c], own[c + 2]);
        if d.abs() < 1e-9 {
            if a[c] <= lo || a[c] >= hi {
                return false;
            }
            continue;
        }
        let (s, t) = ((lo - a[c]) / d, (hi - a[c]) / d);
        from = from.max(s.min(t));
        to = to.min(s.max(t));
    }
    from < to
}

/// Whether a row of dimensions that goes `way` is read the other way: from below or from the
/// right.
fn read_back(way: P2) -> bool {
    way[0] < -1e-9 || way[0].abs() < 1e-9 && way[1] < 0.0
}

/// Which way from the line of such a row its numbers stand: over it as it is read.
pub fn over(way: P2) -> P2 {
    let side = if read_back(way) { -1.0 } else { 1.0 };
    [-way[1] * side, way[0] * side]
}

/// How much higher than usual the numbers of a row of dimensions go, millimetres of paper.
pub fn raised(long: &[f64], scale: f64) -> f64 {
    raised_to(spots(long, scale))
}

fn raised_to(all: Vec<Spot>) -> f64 {
    let rows = all.into_iter().map(|s| match s {
        Spot::Over(row) => f64::from(row),
        _ => 0.0,
    });
    rows.fold(0.0, f64::max) * (style().dim.text + 1.0)
}

/// The middles of those numbers of a row of dimensions, as [`Paper::chain`] draws it, that stand
/// higher than the others.
pub fn raised_numbers(points: &[P2], way: P2, on: P2, scale: f64) -> Vec<P2> {
    let of = |p: P2, w: P2| p[0] * w[0] + p[1] * w[1];
    let points = in_order(points, way);
    let at: Vec<f64> = points.iter().map(|p| of(*p, way)).collect();
    let long: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
    let up = over(way);
    let one = |(i, spot): (usize, Spot)| {
        let [mid, high] = spot.place(long[i], 0.0, scale, false);
        let line = way.map(|v| v * (at[i] + mid));
        let raised = matches!(spot, Spot::Over(1..));
        raised.then(|| plus(line, up, of(on, up) + high))
    };
    let all = spots(&long, scale).into_iter().enumerate();
    all.filter_map(one).collect()
}

/// How far the numbers at the two ends of a row of dimensions go beyond it, millimetres of paper.
pub fn beyond_ends(long: &[f64], scale: f64) -> [f64; 2] {
    let s = &style().dim;
    let all = spots(long, scale);
    let own = |i: Option<usize>, at: Spot| match i.filter(|i| all[*i] == at) {
        Some(i) => room_of(long[i], scale) / scale + s.tick * 0.5 + s.beyond,
        None => s.beyond,
    };
    [
        own((!all.is_empty()).then_some(0), Spot::Before),
        own(all.len().checked_sub(1), Spot::After),
    ]
}

/// So many like steps of a row of sizes, and more, are told as one.
pub const ALIKE: usize = 4;

/// Which of the places `at`, one after another, stay in a row of sizes where many of its steps
/// are alike: `least` of them and more are told as one. And from where to where those go.
fn alike(at: &[f64], least: usize) -> (Vec<usize>, Vec<[usize; 2]>) {
    let gap = |i: usize| at[i + 1] - at[i];
    let (mut left, mut runs) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i + 1 < at.len() {
        let mut j = i + 1;
        while j + 1 < at.len() && (gap(j) - gap(i)).abs() < 1.5 {
            j += 1;
        }
        left.push(i);
        if j - i < least {
            left.extend(i + 1..j);
        } else {
            runs.push([i, j]);
        }
        i = j;
    }
    left.extend(at.len().checked_sub(1));
    (left, runs)
}

/// The words of a run of like steps, from one of the places `at` to another: how long all of
/// them are, and `10x600=` that stands before that.
fn words_of(at: &[f64], [i, j]: [usize; 2]) -> (String, String) {
    let sum = format!("{}", (at[j] - at[i]).round() as i64);
    let one = (at[i + 1] - at[i]).round() as i64;
    (sum, format!("{}\u{d7}{one}=", j - i))
}

/// Whether the second of them stands under the line: both together are longer than that is, it
/// alone is not.
fn goes_under(at: &[f64], run: [usize; 2], scale: f64) -> bool {
    let (sum, told) = words_of(at, run);
    let (text, long) = (style().dim.text * scale, at[run[1]] - at[run[0]]);
    (wide(&sum) + wide(&told) + 0.8) * text > long && (wide(&told) + 0.3) * text < long
}

/// From where to where along a row such words stand under its line, their middle told.
fn under_from([mid, scale]: [f64; 2], words: &str) -> [f64; 2] {
    let half = (wide(words) / 2.0 + 0.15) * style().dim.text * scale;
    [mid - half, mid + half]
}

/// The words before the sum of a run of like steps: where they end along the row, whether they
/// are under its line.
struct Told {
    words: String,
    to: f64,
    under: bool,
}

/// How much higher than usual the numbers of such a row go, millimetres of paper; `at` in any
/// order. `down`: the short ones go under the line.
pub fn raised_steps(at: &[f64], scale: f64, down: bool) -> f64 {
    let mut at = at.to_vec();
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    let (left, runs) = alike(&at, ALIKE);
    let long: Vec<f64> = left.windows(2).map(|w| at[w[1]] - at[w[0]]).collect();
    let under = runs.iter().filter(|run| goes_under(&at, **run, scale));
    let words = |[i, j]: &[usize; 2]| {
        let mid = (at[*i] + at[*j]) / 2.0 - at[0];
        under_from([mid, scale], &words_of(&at, [*i, *j]).1)
    };
    let under: Vec<[f64; 2]> = under.map(words).collect();
    let none = under.is_empty();
    let row = if none { 0.0 } else { style().dim.text + 1.0 };
    let words = if down { under } else { Vec::new() };
    raised_to(spots_off(&long, scale, &words)).max(row)
}

/// A sheet at its scale: so many millimetres of the house to one of the paper.
#[derive(Clone)]
pub struct Paper {
    doc: CadDocument,
    pub scale: f64,
    dims: u32,
    /// The elements of the model that what is drawn now shows, by their names in its file.
    of: Vec<String>,
}

impl Paper {
    pub fn new(scale: f64) -> Result<Paper, String> {
        let s = style();
        let mut doc = CadDocument::with_version(DxfVersion::AC1027);
        doc.header.insertion_units = INSUNITS_MM;
        let said = |e: &dyn std::fmt::Display| e.to_string();
        for (name, pattern) in [(LT_AXIS, &s.axis_mm), (LT_DASHED, &s.dashed_mm)] {
            let mut lt = LineType::new(name);
            let pattern: Vec<f64> = pattern.iter().map(|l| l * scale).collect();
            for &len in &pattern {
                lt.add_element(if len < 0.0 {
                    LineTypeElement::space(len)
                } else {
                    LineTypeElement::dash(len)
                });
            }
            lt.pattern_length = pattern.iter().map(|l| l.abs()).sum();
            // A record of a table needs its own handle: a reader of DXF stops on two of one.
            lt.handle = doc.allocate_handle();
            doc.line_types.add(lt).map_err(|e| said(&e))?;
        }
        let mut font = TextStyle::new(&s.font.style);
        font.font_file = s.font.file.clone();
        font.true_type_font = s.font.name.clone();
        font.handle = doc.allocate_handle();
        doc.text_styles.add(font).map_err(|e| said(&e))?;
        let mut dim = DimStyle::new(&s.dim.style);
        dim.dimtxt = s.dim.text;
        dim.dimasz = s.dim.arrow;
        dim.dimtsz = s.dim.tick;
        dim.dimexo = s.dim.from;
        dim.dimexe = s.dim.beyond;
        dim.dimgap = s.dim.gap;
        dim.dimscale = scale;
        dim.dimdec = 0;
        dim.dimzin = 8;
        dim.dimtad = 1;
        dim.dimtih = false;
        dim.dimtoh = false;
        dim.dimtxsty = s.font.style.clone();
        dim.handle = doc.allocate_handle();
        doc.dim_styles.add(dim).map_err(|e| said(&e))?;
        for l in &layers().layers {
            let mut layer = Layer::new(&l.name);
            layer.color = Color::from_index(i16::from(l.color));
            match l.line.as_str() {
                "axis" => layer.line_type = LT_AXIS.to_string(),
                "dashed" => layer.line_type = LT_DASHED.to_string(),
                _ => {}
            }
            // The edge of the paper is for the screen.
            layer.is_plottable = l.name != "PAPER";
            layer.handle = doc.allocate_handle();
            doc.layers.add(layer).map_err(|e| said(&e))?;
        }
        let mut app = AppId::new(APP);
        app.handle = doc.allocate_handle();
        doc.app_ids.add(app).map_err(|e| said(&e))?;
        Ok(Paper {
            doc,
            scale,
            dims: 0,
            of: Vec::new(),
        })
    }

    /// The file of the sheet. All that was drawn is in it: that is seen here, by reading it again.
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        let bytes = acadrust::DxfWriter::new(&self.doc)
            .write_to_vec()
            .map_err(|e| e.to_string())?;
        let unlike = self.census().unlike(&crate::legible::census(&bytes));
        match unlike.is_empty() {
            true => Ok(bytes),
            false => Err(format!("drawn / in the file: {}", unlike.join(", "))),
        }
    }

    /// What has been drawn.
    fn census(&self) -> Census {
        let kind = |e: &EntityType| match e {
            EntityType::Dimension(_) => "DIMENSION",
            e => e.as_entity().entity_type(),
        };
        let all = self.doc.model_space_entities();
        let all = all.map(|e| (e.common().layer.as_str(), kind(e)));
        let texts = self.doc.entities().filter_map(|e| match e {
            EntityType::Text(t) => Some(t.value.clone()),
            EntityType::MText(t) => Some(t.value.clone()),
            _ => None,
        });
        Census::of(all, texts.collect())
    }

    /// Millimetres of paper in those of the house.
    pub fn mm(&self, paper: f64) -> f64 {
        paper * self.scale
    }

    /// What is drawn from now on shows these elements of the model, named as its file names them:
    /// `guid:<name>` in the XDATA of `SKT`, by which SikkatuCAD goes from a line of a sheet to the
    /// element. None of them: what is drawn belongs to the sheet alone.
    pub fn shows(&mut self, elements: Vec<String>) {
        self.of = elements;
    }

    fn put(&mut self, e: EntityType, layer: &str, ink: Ink, owner: Option<Handle>) {
        self.put_wide(e, layer, ink.weight(), owner);
    }

    fn put_wide(&mut self, mut e: EntityType, layer: &str, wide: LineWeight, to: Option<Handle>) {
        let c = e.common_mut();
        c.layer = layer.to_string();
        c.line_weight = wide;
        match to {
            Some(h) => c.owner_handle = h,
            None if !self.of.is_empty() => {
                let mut says = ExtendedDataRecord::new(APP);
                for name in &self.of {
                    says.add_value(XDataValue::String(format!("guid:{name}")));
                }
                c.extended_data.add_record(says);
            }
            None => {}
        }
        // Entities only fail on a handle clash, which a new document does not have.
        let _ = self.doc.add_entity(e);
    }

    pub fn line(&mut self, a: P2, b: P2, layer: &str, ink: Ink) {
        self.put(line(a, b), layer, ink, None);
    }

    pub fn path(&mut self, points: &[P2], closed: bool, layer: &str, ink: Ink) {
        let mut pl = LwPolyline::new();
        for p in points {
            pl.vertices.push(LwVertex::from_coords(r2(p[0]), r2(p[1])));
        }
        pl.is_closed = closed;
        self.put(EntityType::LwPolyline(pl), layer, ink, None);
    }

    pub fn circle(&mut self, at: P2, r: f64, layer: &str, ink: Ink) {
        let mut e = EntityType::Circle(Circle::from_center_radius(v3(at), r2(r)));
        e.common_mut().linetype = "Continuous".to_string();
        self.put(e, layer, ink, None);
    }

    /// Counterclockwise, by the angles in radians.
    pub fn arc(&mut self, at: P2, r: f64, from: f64, to: f64, layer: &str, ink: Ink) {
        let e = Arc::from_center_radius_angles(v3(at), r2(r), from, to);
        self.put(EntityType::Arc(e), layer, ink, None);
    }

    /// A line on the layer of the axes, whatever is drawn there: with the dashes of an axis.
    pub fn axis(&mut self, a: P2, b: P2) {
        self.line(a, b, "AXIS", Ink::Thin);
    }

    pub fn fill(&mut self, ring: &[P2], fill: Fill) {
        self.fill_all(std::slice::from_ref(&ring.to_vec()), fill);
    }

    /// The same within several outlines at once: those inside another one are holes in it.
    pub fn fill_all(&mut self, rings: &[Vec<P2>], fill: Fill) {
        if rings.is_empty() {
            return;
        }
        let mut h = Hatch::solid();
        for ring in rings {
            let mut path = BoundaryPath::new();
            path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
                ring.iter()
                    .map(|p| Vector2::new(r2(p[0]), r2(p[1])))
                    .collect(),
                true,
            )));
            h.add_path(path);
        }
        let mm = &style().hatch_mm;
        let mut rows = |step: f64, shift: f64, dashes: &[f64], angle: f64| {
            let (sin, cos) = (libm::sin(angle), libm::cos(angle));
            let step = step * self.scale;
            h.pattern.add_line(HatchPatternLine {
                angle,
                base_point: Vector2::new(-sin * shift * step, cos * shift * step),
                offset: Vector2::new(-sin * step, cos * step),
                dash_lengths: dashes.iter().map(|d| d * self.scale).collect(),
            });
        };
        let slant = core::f64::consts::FRAC_PI_4;
        let name = match fill {
            Fill::Solid | Fill::Glass => "",
            Fill::Concrete => {
                rows(mm.concrete, 0.0, &[], slant);
                rows(mm.concrete, 0.5, &[1.2, -0.9], slant);
                "SKT_CONCRETE"
            }
            Fill::Steel => {
                rows(mm.steel, 0.0, &[], slant);
                "SKT_STEEL"
            }
            Fill::Wood => {
                rows(mm.wood, 0.0, &[], 3.0 * slant);
                "SKT_WOOD"
            }
            Fill::Brick => {
                rows(mm.brick, 0.0, &[], slant);
                "SKT_BRICK"
            }
            Fill::Foam => {
                rows(mm.foam, 0.0, &[], slant);
                rows(mm.foam, 0.0, &[], 3.0 * slant);
                "SKT_FOAM"
            }
            Fill::Mortar => {
                rows(mm.mortar, 0.0, &[0.2, -1.4], slant);
                rows(mm.mortar, 0.5, &[0.2, -2.2], slant);
                "SKT_MORTAR"
            }
        };
        if !name.is_empty() {
            h.is_solid = false;
            h.pattern.name = name.to_string();
            h.pattern_scale = 1.0;
        }
        let layer = if fill == Fill::Glass {
            "GLASS"
        } else {
            "HATCH-CUT"
        };
        self.put(EntityType::Hatch(Box::new(h)), layer, Ink::Thin, None);
    }

    /// One line of text, `high` millimetres of paper, its foot at `at`.
    pub fn text(&mut self, value: &str, at: P2, high: f64, stand: Stand, layer: &str) {
        self.text_at(value, at, high, stand, 0.0, layer, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn text_at(
        &mut self,
        value: &str,
        at: P2,
        high: f64,
        stand: Stand,
        turn: f64,
        layer: &str,
        owner: Option<Handle>,
    ) {
        if value.is_empty() {
            return;
        }
        let t = self.letters(value, at, high, stand, turn, owner);
        self.put(EntityType::Text(t), layer, Ink::Thin, owner);
    }

    /// The name of another sheet: with `sheet:<name>` in its XDATA of `SKT`, so that a program that
    /// numbers the sheets of a set anew puts the number it gives to that one there.
    pub fn sheet(&mut self, name: &str, at: P2, high: f64, stand: Stand) {
        let mut t = self.letters(name, at, high, stand, 0.0, None);
        let mut says = ExtendedDataRecord::new(APP);
        says.add_value(XDataValue::String(format!("sheet:{name}")));
        t.common.extended_data.add_record(says);
        self.put(EntityType::Text(t), "TEXT", Ink::Thin, None);
    }

    fn letters(
        &self,
        value: &str,
        at: P2,
        high: f64,
        stand: Stand,
        turn: f64,
        owner: Option<Handle>,
    ) -> Text {
        let mut t = Text::with_value(value, v3(at)).with_height(r2(high * self.scale));
        t.style = style().font.style.clone();
        t.rotation = turn;
        if stand != Stand::Left || owner.is_some() {
            t.horizontal_alignment = match stand {
                Stand::Left => TextHorizontalAlignment::Left,
                Stand::Middle => TextHorizontalAlignment::Center,
                Stand::Right => TextHorizontalAlignment::Right,
            };
            if owner.is_some() {
                t.vertical_alignment = TextVerticalAlignment::Middle;
            }
            t.alignment_point = Some(v3(at));
        }
        t
    }

    /// One line of text along the way `way`, its foot on it at `at`; read from below or from
    /// the right.
    pub fn text_along(&mut self, value: &str, at: P2, high: f64, way: P2, stand: Stand) {
        let back = way[0] < -1e-9 || way[0].abs() < 1e-9 && way[1] < 0.0;
        let way = if back { [-way[0], -way[1]] } else { way };
        let turn = libm::atan2(way[1], way[0]);
        self.text_at(value, at, high, stand, turn, "TEXT", None);
    }

    /// Several lines one under another, the first with its head at `at`.
    pub fn paragraph(&mut self, rows: &[String], at: P2, high: f64, layer: &str) {
        if rows.is_empty() {
            return;
        }
        let mut m = MText::with_value(rows.join("\\P"), v3(at));
        m.height = r2(high * self.scale);
        m.style = style().font.style.clone();
        m.rectangle_width = 0.0;
        m.attachment_point = AttachmentPoint::TopLeft;
        self.put(EntityType::MText(Box::new(m)), layer, Ink::Thin, None);
    }

    /// The distance from `a` to `b` along `way`, one of the axes of the paper or the way between
    /// the two, on a line through `on`, with its number at `spot`; `before_it`: so wide a text
    /// stands before the number on the same line.
    fn dim_row(
        &mut self,
        [a, b]: [P2; 2],
        way: P2,
        on: P2,
        (spot, down): (Spot, bool),
        before_it: f64,
    ) {
        let s = &style().dim;
        let k = self.scale;
        let (a, b, way, spot) = match (read_back(way), spot) {
            (false, _) => (a, b, way, spot),
            (_, Spot::Before) => (b, a, [-way[0], -way[1]], Spot::After),
            (_, Spot::After) => (b, a, [-way[0], -way[1]], Spot::Before),
            _ => (b, a, [-way[0], -way[1]], spot),
        };
        let long = (b[0] - a[0]) * way[0] + (b[1] - a[1]) * way[1];
        let room = room_of(long, k);
        // The line goes on under a number that stands beside it.
        let over = s.beyond * k;
        let beside = room + s.tick * k * 0.5;
        let beyond = match spot {
            Spot::Before => [beside, over],
            Spot::After => [over, beside],
            Spot::Over(_) => [over; 2],
        };
        let [at, up] = spot.place(long, room, k, down);
        let along = at + before_it / 2.0;
        self.size([a, b], way, on, Number { along, up, beyond });
    }

    /// The distance from `a` to `b` along `way`, which is read to the right or upwards, on a line
    /// through `on`.
    pub(crate) fn size(&mut self, [a, b]: [P2; 2], way: P2, on: P2, n: Number) {
        let s = &style().dim;
        let k = self.scale;
        let up = [-way[1], way[0]];
        let of = |p: P2, w: P2| p[0] * w[0] + p[1] * w[1];
        let foot = |p: P2| plus(p, up, of(on, up) - of(p, up));
        let (p, q) = (foot(a), foot(b));
        let long = far(p, q);
        if long < 0.5 {
            return;
        }
        self.dims += 1;
        let name = format!("*D{}", self.dims);
        let mut block = BlockRecord::new(&name);
        block.handle = self.doc.allocate_handle();
        let owner = block.handle;
        block.block_entity_handle = self.doc.allocate_handle();
        block.block_end_handle = self.doc.allocate_handle();
        let _ = self.doc.block_records.add(block);
        let own = Some(owner);
        for (from, to) in [(a, p), (b, q)] {
            let d = far(from, to);
            if d > s.from * k {
                let out = [(to[0] - from[0]) / d, (to[1] - from[1]) / d];
                let (x, y) = (plus(from, out, s.from * k), plus(to, out, s.beyond * k));
                self.put(line(x, y), "DIM", Ink::Thin, own);
            }
        }
        let value = format!("{}", long.round() as i64);
        let (from, to) = (plus(p, way, -n.beyond[0]), plus(q, way, n.beyond[1]));
        self.put(line(from, to), "DIM", Ink::Thin, own);
        let half = style().stroke_mm() * k;
        let slant = [way[0] + up[0], way[1] + up[1]];
        for c in [p, q] {
            self.put(
                line(plus(c, slant, -half), plus(c, slant, half)),
                "DIM",
                Ink::Seen,
                own,
            );
        }
        let mid = plus(plus(p, way, n.along), up, n.up);
        let turn = libm::atan2(way[1], way[0]);
        self.text_at(&value, mid, s.text, Stand::Middle, turn, "DIM", own);
        // Measured along its line, however far from it each of the two points is.
        let mut d = DimensionLinear::rotated(v3(a), v3(b), turn);
        d.definition_point = v3(q);
        let base = &mut d.base;
        base.definition_point = v3(q);
        base.style_name = s.style.clone();
        base.block_name = name;
        base.text_middle_point = v3(mid);
        // Where a program would put it by itself.
        let there = (n.along - long / 2.0).abs() < 1e-6 && (n.up - s.over() * k).abs() < 1e-6;
        base.text_user_positioned = !there || room_of(long, k) > long;
        base.actual_measurement = r2(long);
        let d = EntityType::Dimension(Box::new(Dimension::Linear(d)));
        self.put(d, "DIM", Ink::Thin, None);
    }

    pub fn dim(&mut self, a: P2, b: P2, way: P2, on: P2) {
        self.chain(&[a, b], way, on);
    }

    /// A row of dimensions from point to point; where one is too short for its number that
    /// stands beside the row at its ends, and a row higher inside it.
    pub fn chain(&mut self, points: &[P2], way: P2, on: P2) {
        self.chain_by(points, way, on, false, &[]);
    }

    /// The same, where `down` tells that such numbers go under the line, and `before` how wide a
    /// text there is before the number of each.
    pub fn chain_by(&mut self, points: &[P2], way: P2, on: P2, down: bool, before: &[f64]) {
        self.chain_off(points, way, on, (down, before, &[]));
    }

    /// The same with other words where those under the line begin, see [`spots_off`].
    fn chain_off(
        &mut self,
        points: &[P2],
        way: P2,
        on: P2,
        (down, before, words): (bool, &[f64], &[[f64; 2]]),
    ) {
        let of = |p: P2| p[0] * way[0] + p[1] * way[1];
        let points = in_order(points, way);
        let long: Vec<f64> = points.windows(2).map(|w| of(w[1]) - of(w[0])).collect();
        let all = points.windows(2).zip(spots_off(&long, self.scale, words));
        for (i, (w, spot)) in all.enumerate() {
            let text = before.get(i).copied().unwrap_or(0.0);
            self.dim_row([w[0], w[1]], way, on, (spot, down), text);
        }
    }

    /// One size with its number at a part of its line.
    pub fn dim_at(&mut self, ends: [P2; 2], way: P2, on: P2, at: f64) {
        self.dim_row(
            ends,
            way,
            on,
            (Spot::Over(0), false),
            self.before(ends, way, at),
        );
    }

    /// The box that number stands in.
    pub fn number_at(&self, ends: [P2; 2], way: P2, on: P2, at: f64) -> [f64; 4] {
        let own = self.boxes(&ends, way, on, false, &[]);
        let to = plus([0.0; 2], way, self.before(ends, way, at) / 2.0);
        let [x0, y0, x1, y1] = own.first().copied().unwrap_or_default();
        [x0 + to[0], y0 + to[1], x1 + to[0], y1 + to[1]]
    }

    /// Twice as far as the number goes from the middle of its line.
    fn before(&self, [a, b]: [P2; 2], way: P2, at: f64) -> f64 {
        let long = (b[0] - a[0]) * way[0] + (b[1] - a[1]) * way[1];
        long * (2.0 * at - 1.0)
    }

    /// The boxes the numbers of such a row along an axis stand in.
    pub fn numbers(&self, points: &[P2], way: P2, on: P2, down: bool) -> Vec<[f64; 4]> {
        self.boxes(points, way, on, down, &[])
    }

    fn boxes(&self, points: &[P2], way: P2, on: P2, down: bool, before: &[f64]) -> Vec<[f64; 4]> {
        number_boxes(points, way, on, self.scale, (down, before))
    }

    /// Such a row where many of the steps are alike: so many of them and more are told as one,
    /// `10x600=` before their sum. `down`: short ones have their numbers under the line. The
    /// boxes its texts stand in.
    pub fn steps(
        &mut self,
        points: &[P2],
        way: P2,
        on: P2,
        (down, least): (bool, usize),
    ) -> Vec<[f64; 4]> {
        let (left, before, told) = self.stepped(points, way, least);
        for t in &told {
            let turn = libm::atan2(way[1], way[0]);
            let at = self.end_of(t, way, on);
            self.put_middle(&t.words, at, style().dim.text, turn, None);
        }
        let off = self.off_told(&left, way, &told, down);
        self.chain_off(&left, way, on, (down, &before, &off));
        let boxes = boxes_off(&left, way, on, self.scale, (down, &before, &off));
        self.with_told(boxes, &told, way, on)
    }

    /// From where to where along a row the words of it under its line stand, where its short
    /// numbers go there too.
    fn off_told(&self, left: &[P2], way: P2, told: &[Told], down: bool) -> Vec<[f64; 2]> {
        let of = |p: &P2| p[0] * way[0] + p[1] * way[1];
        let first = left.first().map_or(0.0, of);
        let half = |t: &Told| self.mm(wide(&t.words) / 2.0 * style().dim.text);
        let of = |t: &Told| under_from([t.to - half(t) - first, self.scale], &t.words);
        told.iter().filter(|t| down && t.under).map(of).collect()
    }

    /// Where the words before a sum end: on the line of its number, or as far under the row.
    fn end_of(&self, t: &Told, way: P2, on: P2) -> P2 {
        let s = &style().dim;
        let up = [-way[1], way[0]];
        let off = self.mm(s.gap + s.text / 2.0 + 0.2);
        let level = on[0] * up[0] + on[1] * up[1] + if t.under { -off } else { off };
        plus([way[0] * t.to, way[1] * t.to], up, level)
    }

    /// The boxes of the numbers of a row, and those of the words under it.
    fn with_told(&self, mut boxes: Vec<[f64; 4]>, told: &[Told], way: P2, on: P2) -> Vec<[f64; 4]> {
        let text = self.mm(style().dim.text);
        for t in told.iter().filter(|t| t.under) {
            let end = self.end_of(t, way, on);
            let ends = [0.15, -wide(&t.words) - 0.15].map(|v| plus(end, way, v * text));
            let up = [-way[1], way[0]].map(|v| (v * text / 2.0).abs());
            let [x, y] = [0, 1].map(|k| [ends[0][k].min(ends[1][k]), ends[0][k].max(ends[1][k])]);
            boxes.push([x[0] - up[0], y[0] - up[1], x[1] + up[0], y[1] + up[1]]);
        }
        boxes
    }

    /// The boxes the texts of a row of steps stand in.
    pub fn step_boxes(
        &self,
        points: &[P2],
        way: P2,
        on: P2,
        (down, least): (bool, usize),
    ) -> Vec<[f64; 4]> {
        let (left, before, told) = self.stepped(points, way, least);
        let off = self.off_told(&left, way, &told, down);
        let boxes = boxes_off(&left, way, on, self.scale, (down, &before, &off));
        self.with_told(boxes, &told, way, on)
    }

    /// The points of a row of steps that are left where many of them are alike, how wide a text
    /// there is before the number of each, and those texts.
    fn stepped(&self, points: &[P2], way: P2, least: usize) -> (Vec<P2>, Vec<f64>, Vec<Told>) {
        let of = |p: P2| p[0] * way[0] + p[1] * way[1];
        let points = in_order(points, way);
        let at: Vec<f64> = points.iter().map(|p| of(*p)).collect();
        let s = &style().dim;
        let (mut left, mut runs) = alike(&at, least);
        if least < ALIKE {
            // A few of them only where their words are no longer than they are.
            let fits = |[i, j]: &[usize; 2]| {
                let (sum, told) = words_of(&at, [*i, *j]);
                let long = self.mm((wide(&sum) + wide(&told) + 0.8) * s.text);
                j - i >= ALIKE || long < at[*j] - at[*i]
            };
            let all = runs.clone();
            runs.retain(fits);
            let gone = all.iter().filter(|r| !runs.contains(r));
            left.extend(gone.flat_map(|[i, j]| i + 1..*j));
            left.sort_unstable();
        }
        let mut before = vec![0.0; left.len()];
        let mut texts = Vec::new();
        for [i, j] in runs {
            let mid = (at[i] + at[j]) / 2.0;
            let (sum, words) = words_of(&at, [i, j]);
            let under = goes_under(&at, [i, j], self.scale);
            let to = if under {
                mid + self.mm(wide(&words) / 2.0 * s.text)
            } else {
                // Before the number of the sum, on the same line, both in the middle of it.
                let own = self.mm((wide(&words) + 0.15) * s.text);
                if let Some(n) = left.iter().position(|k| *k == i) {
                    before[n] = own;
                }
                mid + own / 2.0 - self.mm((wide(&sum) / 2.0 + 0.15) * s.text)
            };
            texts.push(Told { words, to, under });
        }
        let left = left.into_iter().map(|i| points[i]).collect();
        (left, before, texts)
    }

    /// A text that ends at a point, its middle at the height of it.
    fn put_middle(&mut self, value: &str, at: P2, high: f64, turn: f64, owner: Option<Handle>) {
        let mut t = Text::with_value(value, v3(at)).with_height(r2(high * self.scale));
        t.style = style().font.style.clone();
        t.rotation = turn;
        t.horizontal_alignment = TextHorizontalAlignment::Right;
        t.vertical_alignment = TextVerticalAlignment::Middle;
        t.alignment_point = Some(v3(at));
        self.put(EntityType::Text(t), "DIM", Ink::Thin, owner);
    }

    /// The marks of axes that go out of a drawing along `out`, with the last piece of each: two
    /// that are nearer to each other than their circles are large go apart there. The boxes the
    /// circles stand in.
    pub fn bubbles(&mut self, all: &[(P2, &str)], out: P2) -> Vec<[f64; 4]> {
        const APART: f64 = 8.6;
        let way = [out[1].abs(), out[0].abs()];
        let least = self.mm(APART);
        let own = |p: P2| p[0] * way[0] + p[1] * way[1];
        let places = all.iter().enumerate();
        let places: Vec<f64> = places
            .map(|(i, (p, _))| own(*p) - i as f64 * least)
            .collect();
        let mut boxes = Vec::new();
        for (i, ((at, label), place)) in all.iter().zip(in_turn(&places)).enumerate() {
            let to = plus(*at, way, place + i as f64 * least - own(*at));
            let from = plus(*at, out, -self.mm(BUBBLE_END));
            self.axis(from, plus(to, out, -self.mm(4.0)));
            self.bubble(to, label);
            let r = self.mm(4.0);
            boxes.push([to[0] - r, to[1] - r, to[0] + r, to[1] + r]);
        }
        boxes
    }

    /// The mark of an axis in its circle.
    fn bubble(&mut self, at: P2, label: &str) {
        let high = style().letters_mm.head;
        self.circle(at, self.mm(4.0), "AXIS", Ink::Seen);
        let room = 6.4 / wide(label).max(1.0);
        let high = high.min(room);
        self.text(
            label,
            [at[0], at[1] - self.mm(high / 2.0)],
            high,
            Stand::Middle,
            "TEXT",
        );
    }

    /// A joint that is drawn elsewhere: a circle about it, on a shelf its number over that of
    /// the sheet; the shelf stands at `shelf`, to its right or to its left.
    pub fn callout(&mut self, at: P2, shelf: P2, number: &str, sheet: &str) {
        let r = self.mm(3.0);
        self.circle(at, r, "TEXT", Ink::Seen);
        let d = far(at, shelf).max(1e-6);
        let way = [(shelf[0] - at[0]) / d, (shelf[1] - at[1]) / d];
        self.line(plus(at, way, r), shelf, "TEXT", Ink::Thin);
        let high = style().letters_mm.usual;
        let long = self.mm(wide(number).max(wide(sheet)) * high + 1.6);
        let to = if way[0] < -0.01 { -long } else { long };
        self.line(shelf, [shelf[0] + to, shelf[1]], "TEXT", Ink::Thin);
        let mid = shelf[0] + to / 2.0;
        self.text(
            number,
            [mid, shelf[1] + self.mm(0.8)],
            high,
            Stand::Middle,
            "TEXT",
        );
        let under = shelf[1] - self.mm(high + 0.8);
        self.sheet(sheet, [mid, under], high, Stand::Middle);
    }

    /// One end of the line a cut goes along: a short thick line at `at` that goes on along
    /// `out`, and an arrow the way `looks` with the name of the cut. The box it stands in.
    pub fn cut_mark(&mut self, at: P2, out: P2, looks: P2, name: &str) -> [f64; 4] {
        let k = self.scale;
        let (a, b) = (plus(at, out, 1.0 * k), plus(at, out, 6.0 * k));
        self.line(a, b, "TEXT", Ink::Frame);
        let tail = plus(b, out, -k);
        self.arrow(tail, plus(tail, looks, 5.0 * k));
        let (foot, stand, all) = cut_name(k, (at, out, looks), name);
        self.text(name, foot, CUT_NAME_MM, stand, "TEXT");
        all
    }

    /// The same with the number of the sheet the cut is on beside its name.
    pub fn cut_mark_on(&mut self, end: (P2, P2, P2), name: &str, sheet: &str) -> [f64; 4] {
        let (at, out, looks) = end;
        self.cut_mark(at, out, looks, name);
        let (_, _, beside, all) = cut_told(self.scale, end, name, sheet);
        self.sheet(sheet, beside, SHEET_NAME_MM, Stand::Left);
        all
    }

    /// The box the end of such a line would stand in.
    pub fn cut_box(&self, at: P2, out: P2, looks: P2, name: &str) -> [f64; 4] {
        cut_box(self.scale, (at, out, looks), name)
    }

    /// Notes in a column whose lines begin at `x`: to the right of it, or to the left.
    pub fn notes(&mut self, notes: &[Note], x: f64, right: bool) {
        let high = style().letters_mm.usual;
        let step = high * NOTE_STEP;
        for (n, y) in note_places(notes, self.scale) {
            let widest = n.over.lines().chain(n.under.lines()).map(wide);
            let long = self.mm(widest.fold(0.0, f64::max) * high + 1.5);
            let (from, to) = if right { (x, x + long) } else { (x - long, x) };
            let near = if right { from } else { to };
            self.line(n.at, [near, y], "TEXT", Ink::Thin);
            self.line([from, y], [to, y], "TEXT", Ink::Thin);
            self.dot(n.at);
            let left = from + self.mm(0.6);
            let count = n.over.lines().count();
            for (i, t) in n.over.lines().enumerate() {
                let up = self.mm(0.8 + (count - 1 - i) as f64 * step);
                self.text(t, [left, y + up], high, Stand::Left, "TEXT");
            }
            for (i, t) in n.under.lines().enumerate() {
                let down = self.mm(0.9 + high + i as f64 * step);
                self.text(t, [left, y - down], high, Stand::Left, "TEXT");
            }
        }
    }

    pub fn dot(&mut self, at: P2) {
        let r = self.mm(0.35);
        let ring: Vec<P2> = [
            [1.0, 0.4],
            [0.4, 1.0],
            [-0.4, 1.0],
            [-1.0, 0.4],
            [-1.0, -0.4],
            [-0.4, -1.0],
            [0.4, -1.0],
            [1.0, -0.4],
        ]
        .iter()
        .map(|d| plus(at, *d, r))
        .collect();
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            ring.iter()
                .map(|p| Vector2::new(r2(p[0]), r2(p[1])))
                .collect(),
            true,
        )));
        let mut h = Hatch::solid();
        h.add_path(path);
        self.put(EntityType::Hatch(Box::new(h)), "TEXT", Ink::Thin, None);
    }

    /// A line a drawing is broken off at: thin, with a bend in its middle, a little longer than
    /// what it breaks.
    pub fn broken(&mut self, a: P2, b: P2) {
        let long = far(a, b);
        if long < 1.0 {
            return;
        }
        let way = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
        let up = [-way[1], way[0]];
        let (over, half) = (self.mm(2.0), self.mm(1.2).min(long / 4.0));
        let mid = plus(a, way, long / 2.0);
        let ring = [
            plus(a, way, -over),
            plus(mid, way, -half),
            plus(plus(mid, way, -half / 2.0), up, half * 2.0),
            plus(plus(mid, way, half / 2.0), up, -half * 2.0),
            plus(mid, way, half),
            plus(b, way, over),
        ];
        self.path(&ring, false, "TEXT", Ink::Thin);
    }

    /// A thin line with an arrow at its head.
    pub fn arrow(&mut self, tail: P2, head: P2) {
        let long = far(tail, head);
        if long < 1e-6 {
            return;
        }
        let way = [(head[0] - tail[0]) / long, (head[1] - tail[1]) / long];
        let up = [-way[1], way[0]];
        let back = plus(head, way, -self.mm(2.4));
        self.line(tail, head, "TEXT", Ink::Seen);
        for k in [1.0, -1.0] {
            self.line(plus(back, up, k * self.mm(0.7)), head, "TEXT", Ink::Seen);
        }
    }

    /// The mark of a height with a shelf to its right: a corner that stands on it, or one that
    /// hangs under it.
    pub fn level(&mut self, at: P2, value: &str, up: bool) {
        // Its number is over its shelf on either side of the height.
        self.level_at(at, value, if up { [3.4, 1.0] } else { [6.6, -1.0] }, true);
    }

    /// The same as low as it can be, with its shelf to the right or to the left: marks of heights that
    /// stand one over another.
    pub fn level_low(&mut self, at: P2, value: &str, up: bool, right: bool) {
        self.level_at(
            at,
            value,
            if up {
                [LOW_MM, 1.0]
            } else {
                [LOW_MM + 3.1, -1.0]
            },
            right,
        );
    }

    fn level_at(&mut self, at: P2, value: &str, [h, k]: [f64; 2], right: bool) {
        let side = if right { 1.0 } else { -1.0 };
        let (a, h) = (self.mm(2.0), self.mm(h));
        self.line([at[0] - a, at[1] + k * a], at, "TEXT", Ink::Seen);
        self.line(at, [at[0] + a, at[1] + k * a], "TEXT", Ink::Seen);
        let shelf = [at[0], at[1] + k * h];
        self.line(at, shelf, "TEXT", Ink::Thin);
        let high = style().letters_mm.usual;
        let end = [at[0] + side * self.mm(wide(value) * high + 1.5), shelf[1]];
        self.line(shelf, end, "TEXT", Ink::Thin);
        let from = plus(
            shelf,
            [side * 0.8, if h > self.mm(3.0) { 0.8 } else { 0.6 }],
            self.scale,
        );
        let stand = if right { Stand::Left } else { Stand::Right };
        self.text(value, from, high, stand, "TEXT");
    }

    /// The box a low mark of a height stands in at the scale 1:`k`.
    pub fn level_box(k: f64, at: P2, value: &str, up: bool, right: bool) -> [f64; 4] {
        let long = (wide(value) * style().letters_mm.usual + 1.5) * k;
        let [x0, x1] = if right {
            [-2.0 * k, long]
        } else {
            [-long, 2.0 * k]
        };
        let [y0, y1] = if up {
            [0.0, LOW_MM + 3.1]
        } else {
            [-LOW_MM - 3.1, 0.0]
        };
        [at[0] + x0, at[1] + y0 * k, at[0] + x1, at[1] + y1 * k]
    }

    /// The number of a drawing in its circle with its name, in one line or in more, and its
    /// scale, their left end at `at`.
    pub fn head(&mut self, at: P2, number: &str, name: &[String], scale: &str) {
        let l = &style().letters_mm;
        let mut x = at[0];
        if !number.is_empty() {
            let r = self.mm(4.5);
            self.circle([x + r, at[1] + self.mm(1.6)], r, "TEXT", Ink::Seen);
            let foot = [x + r, at[1] + self.mm(1.6 - l.head / 2.0)];
            self.text(number, foot, l.head, Stand::Middle, "TEXT");
            x += 2.0 * r + self.mm(2.0);
        }
        for (i, row) in name.iter().rev().enumerate() {
            let foot = at[1] + self.mm(0.8 + i as f64 * TITLE_ROW * l.head);
            self.text(row, [x, foot], l.head, Stand::Left, "TEXT");
        }
        let long = self.mm(name.iter().map(|t| wide(t)).fold(0.0, f64::max) * l.head);
        self.line([x, at[1]], [x + long, at[1]], "TEXT", Ink::Seen);
        let foot = [x, at[1] - self.mm(l.usual + 1.0)];
        self.text(scale, foot, l.usual, Stand::Left, "TEXT");
    }

    /// The room inside the frame of a sheet whose lower left corner is at `at`.
    pub fn inside(&self, at: P2, format: &str) -> [P2; 2] {
        let [w, h] = sheets().formats_mm[format];
        let [l, b, r, t] = sheets().margins_mm;
        let k = self.scale;
        [
            [at[0] + l * k, at[1] + b * k],
            [at[0] + (w - r) * k, at[1] + (h - t) * k],
        ]
    }

    /// The edge of the paper, its frame, the title block in the lower right corner and the table
    /// beside the frame, the lower left corner of the paper at `at`.
    pub fn frame(&mut self, at: P2, format: &str, t: &Title) {
        self.shows(Vec::new());
        let size = sheets().formats_mm[format];
        let k = self.scale;
        let on = |p: P2| [at[0] + p[0] * k, at[1] + p[1] * k];
        let ring = |a: P2, b: P2| [a, [b[0], a[1]], b, [a[0], b[1]]];
        self.path(&ring(at, on(size)), true, "PAPER", Ink::Thin);
        let [lo, hi] = self.inside(at, format);
        self.path(&ring(lo, hi), true, "FRAME", Ink::Frame);
        let name = match t.scale.is_empty() {
            true => t.name.clone(),
            false => format!("{} ({})", t.name, t.scale),
        };
        let own = block();
        let graphs = [
            ("2", t.house.clone()),
            ("3", own.building.clone()),
            ("4", name),
            ("6", own.stage.clone()),
            ("7", t.number.clone()),
            ("9", MAKER.to_string()),
            ("11.1", MAKER.to_string()),
            ("13.1", month(&t.date)),
            ("26", format.to_string()),
        ];
        let (all, rows) = form::drawn(size, &graphs);
        for ([a, b], wide) in all {
            let e = line(on(a), on(b));
            self.put_wide(e, "FRAME", LineWeight::Value(wide), None);
        }
        for r in rows {
            let turn = if r.upright {
                core::f64::consts::FRAC_PI_2
            } else {
                0.0
            };
            self.text_at(&r.text, on(r.at), r.high, Stand::Left, turn, "TITLE", None);
        }
        // Under the frame, beside the name of the format: what a builder asks of any sheet.
        let [left, below, right, _] = sheets().margins_mm;
        let [wide_mm, _] = sheets().title_mm;
        let end = size[0] - right - UNDER_MM;
        let small = 1.8;
        let said = format!("{} \u{b7} {}", t.units, t.date);
        let room = end - left.max(end - wide_mm);
        let high = (room / wide(&said).max(1.0)).min(small);
        let foot = on([end - 1.0, (below - high) / 2.0]);
        self.text_at(&said, foot, high, Stand::Right, 0.0, "TITLE", None);
    }
}

/// The points of a row of dimensions one after another, each once.
fn in_order(points: &[P2], way: P2) -> Vec<P2> {
    let of = |p: &P2| p[0] * way[0] + p[1] * way[1];
    let mut points = points.to_vec();
    points.sort_by(|a, b| of(a).total_cmp(&of(b)));
    points.dedup_by(|a, b| (of(a) - of(b)).abs() < 0.5);
    points
}

fn line(a: P2, b: P2) -> EntityType {
    let (a, b) = (v3(a), v3(b));
    EntityType::Line(Line::from_coords(a.x, a.y, 0.0, b.x, b.y, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_of_the_sheets_are_read() {
        assert!(sheets().scales.contains(&10.0) && sheets().scales.contains(&100.0));
        assert_eq!(style().letters_mm.usual, 2.5);
        assert!(layers().layers.iter().any(|l| l.name == "HATCH-CUT"));
    }

    /// Measured with the fonts SikkatuCAD draws with, by another program (fontTools).
    #[test]
    fn letters_are_as_wide_as_in_sikkatucad() {
        for (text, long) in [
            ("Rafter RA1, 50\u{d7}150", 13.81),
            ("Tama\u{f1}o de la l\u{e1}mina, \u{bf}cu\u{e1}l?", 19.63),
            (
                "\u{41c}\u{430}\u{441}\u{441}\u{430},\u{a0}\u{43a}\u{433} 12\u{b0}",
                9.66,
            ),
            (
                "\u{e08}\u{e33}\u{e19}\u{e27}\u{e19}\u{e02}\u{e2d}\u{e07}",
                5.92,
            ),
        ] {
            assert!((wide(text) - long).abs() < 0.05, "{text}: {}", wide(text));
        }
    }

    #[test]
    fn a_text_breaks_where_it_is_too_wide() {
        let rows = lines("one two three four", wide("one two") + 0.1);
        assert_eq!(rows, ["one two", "three", "four"]);
        // Not between a number and what it counts.
        let rows = lines("one 2\u{a0}three", wide("one 2") + 0.1);
        assert_eq!(rows, ["one", "2\u{a0}three"]);
        let rows = lines("one of 300 mm, two", wide("one of 300") + 0.1);
        assert_eq!(rows, ["one of", "300\u{a0}mm,", "two"]);
        let rows = lines("one 20 %\u{3002}", wide("one 20") + 0.1);
        assert_eq!(rows, ["one", "20\u{a0}%\u{3002}"]);
        // Nor inside a word, though it stands alone and is too long.
        assert_eq!(lines("gusset", 3.0), ["gusset"]);
        assert_eq!(longest("a gusset"), wide("gusset"));
    }

    /// Chinese has no spaces and breaks between any two letters, but no line begins with a comma or
    /// ends with a bracket that opens.
    #[test]
    fn chinese_breaks_between_its_letters() {
        let two = "\u{4e00}\u{4e01}";
        let rows = |text: &str| lines(text, 2.9);
        assert_eq!(rows("\u{4e00}\u{4e01}\u{4e03}"), [two, "\u{4e03}"]);
        let comma = rows("\u{4e00}\u{4e01}\u{ff0c}\u{4e03}");
        assert_eq!(comma, ["\u{4e00}", "\u{4e01}\u{ff0c}", "\u{4e03}"]);
        let opens = rows("\u{4e00}\u{ff08}\u{4e01}\u{4e03}");
        assert_eq!(opens, ["\u{4e00}", "\u{ff08}\u{4e01}", "\u{4e03}"]);
        // With a space in it too, and a mark of Latin letters stays whole.
        assert_eq!(
            rows("\u{4e00}\u{4e01}RA1 \u{4e03}"),
            [two, "RA1", "\u{4e03}"]
        );
    }

    /// Thai has none between its words either: a word too long by itself is parted, but nothing
    /// that is written over, under, before or after a letter goes without it.
    #[test]
    fn thai_keeps_its_vowels_with_their_letters() {
        let long = "\u{e15}\u{e31}\u{e14}\u{e1b}\u{e25}\u{e32}\u{e22}\u{e40}\u{e2a}\u{e32}";
        let rows = lines(&format!("one {long}"), 3.4);
        assert_eq!(rows.concat(), format!("one{long}"));
        let [a, b, c] = &rows[1..] else {
            panic!("{rows:?}")
        };
        assert_eq!(a, "\u{e15}\u{e31}\u{e14}\u{e1b}");
        assert_eq!(b, "\u{e25}\u{e32}\u{e22}");
        assert_eq!(c, "\u{e40}\u{e2a}\u{e32}");
        // One that has room in a line of its own is not.
        let rows = lines(&format!("one {long}"), wide(long) + 0.1);
        assert_eq!(rows, ["one", long]);
    }

    #[test]
    fn a_short_size_has_its_number_beside_it() {
        // At 1:10 a number of two digits needs some 45 mm.
        let at = |long: &[f64]| spots(long, 10.0);
        assert_eq!(
            at(&[30.0, 200.0, 30.0]),
            [Spot::Before, Spot::Over(0), Spot::After]
        );
        assert_eq!(at(&[8.0]), [Spot::After]);
        let inside = at(&[100.0, 20.0, 20.0, 100.0]);
        assert_eq!(inside[1..3], [Spot::Over(1), Spot::Over(2)]);
        // Many of them take as many rows as keep them apart.
        let rows = at(&[100.0, 24.0, 15.0, 24.0, 40.0, 100.0]);
        assert_eq!(
            rows[1..5],
            [Spot::Over(1), Spot::Over(2), Spot::Over(3), Spot::Over(1)]
        );
        assert_eq!(raised(&[100.0, 20.0, 100.0], 10.0), style().dim.text + 1.0);
    }

    #[test]
    fn a_raised_number_stands_where_it_is_told() {
        for way in [[0.6, 0.8], [-0.6, -0.8], [0.0, -1.0]] {
            let at = [0.0, 100.0, 120.0, 220.0].map(|v| plus([0.0; 2], way, v));
            let mut p = Paper::new(10.0).unwrap();
            p.chain(&at, way, [0.0; 2]);
            let told = raised_numbers(&at, way, [0.0; 2], 10.0);
            assert_eq!(told.len(), 1);
            let dxf = String::from_utf8(p.bytes().unwrap()).unwrap();
            let rows: Vec<&str> = dxf.lines().map(str::trim).collect();
            let pairs = rows.as_chunks::<2>().0;
            let n = pairs.iter().position(|g| *g == ["1", "20"]).unwrap();
            let from = pairs[..n]
                .iter()
                .rposition(|g| *g == ["0", "TEXT"])
                .unwrap();
            let middle = ["11", "21"].map(|code| {
                let own = pairs[from..].iter().find(|g| g[0] == code).unwrap();
                own[1].parse::<f64>().unwrap()
            });
            assert!(far(told[0], middle) < 0.1, "{way:?}: {told:?} {middle:?}");
        }
    }

    #[test]
    fn steps_too_many_for_their_line_go_under_it() {
        let row = |step: f64| {
            let at: Vec<P2> = (0..=4).map(|i| [f64::from(i) * step, 0.0]).collect();
            let mut p = Paper::new(100.0).unwrap();
            let boxes = p.steps(&at, [1.0, 0.0], [0.0, -700.0], (true, ALIKE));
            let of = |v: [f64; 4]| [v[0], v[2]].map(|x| (0.0..=4.0 * step).contains(&x));
            assert!(boxes.iter().all(|b| of(*b) == [true; 2]), "{boxes:?}");
            let high: Vec<bool> = boxes.iter().map(|b| b[1] > -700.0).collect();
            let at: Vec<f64> = at.iter().map(|q| q[0]).collect();
            (high, raised_steps(&at, 100.0, true) > 0.0)
        };
        assert_eq!(row(700.0), (vec![true], false));
        assert_eq!(row(400.0), (vec![true, false], true));
    }

    #[test]
    fn short_numbers_go_under_the_words_of_such_steps() {
        let at = [0.0, 395.0, 790.0, 1185.0, 1580.0, 1895.0, 2250.0, 5000.0];
        let points = at.map(|v| [v, 0.0]);
        let one = style().dim.text + 1.0;
        // One of the two short numbers beside the words, the other one under them.
        for down in [false, true] {
            let mut p = Paper::new(100.0).unwrap();
            let boxes = p.steps(&points, [1.0, 0.0], [0.0, -700.0], (down, ALIKE));
            assert_eq!(boxes, {
                let p = Paper::new(100.0).unwrap();
                p.step_boxes(&points, [1.0, 0.0], [0.0, -700.0], (down, ALIKE))
            });
            for (i, a) in boxes.iter().enumerate() {
                let apart = |b: &[f64; 4]| {
                    a[2] <= b[0] + 60.0 || b[2] <= a[0] + 60.0 || a[3] <= b[1] || b[3] <= a[1]
                };
                assert!(boxes[..i].iter().all(apart), "{down}: {boxes:?}");
            }
            let raised = raised_steps(&at, 100.0, down);
            assert!((raised - 2.0 * one).abs() < 1e-9, "{down}: {raised}");
        }
    }

    #[test]
    fn dimensions_have_their_pictures() {
        let mut p = Paper::new(10.0).unwrap();
        p.chain(
            &[[0.0, 0.0], [500.0, 0.0], [530.0, 0.0]],
            [1.0, 0.0],
            [0.0, -100.0],
        );
        p.dim([0.0, 0.0], [300.0, 400.0], [0.6, 0.8], [-80.0, 60.0]);
        p.fill(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0]], Fill::Concrete);
        let text = String::from_utf8(p.bytes().unwrap()).unwrap();
        for name in ["*D1", "*D2", "*D3", "SKT_CONCRETE"] {
            assert!(text.contains(name), "{name}");
        }
        assert!(text.contains("AcDbAlignedDimension"));
    }
}
