// SPDX-License-Identifier: AGPL-3.0-or-later
//! The pages of a PDF, as the spike S-GEOPDF of PR 3.8 chose to read them: each page as
//! lines of text, and a page without text (a scan) as an image for a model that reads
//! pictures. `pdf_oxide` 0.3.78, pure Rust (MIT OR Apache-2.0).
//!
//! `pdf_oxide` gives text three ways. Its page text (`extract_text`) loses tables whose
//! cells it reads as separate blocks; its characters (`extract_chars`) come out wrong for
//! Type 3 fonts (Chinese and Thai as Chromium writes them). Its spans (`extract_spans`, a
//! run of text with its box) are right everywhere, so the lines are built here from
//! spans: spans whose middles lie within half a line height of each other form a line,
//! left to right, with a space where the gap is wider than 0.15 of the height. A row of a
//! table then stays one line with its cells in order, which is what the quote of a value
//! (a row of the report) is checked against ([`found`], [`line_of`]). The model is shown the
//! same lines with the gaps of the page in them ([`Page::laid`]).
//!
//! Text on its side (the headings of narrow columns, a sheet that is printed lying) is taken
//! letter by letter: of its spans `pdf_oxide` drops letters. Which way it is read the spans
//! tell, whose letters are in order. A line of such text is one word of the line of the page
//! that it ends in, so that the headings of a table are one line over it as others are.
//!
//! One correction of `pdf_oxide` is undone here. Its span builder joins two runs of digits
//! that stand a column gap apart (0.4 to 1.3 of the font size) with a decimal point, for
//! forms that print the cents of an amount in a box of their own ("DECIMAL VALUE MERGE" in
//! `extractors/text.rs` of 0.3.78); in a table of a report that turns the liquid limit 34
//! and the plastic limit 17 of one row into the number 34.17. The point it inserts keeps
//! the gap as its width, while a printed point is a third of the font size or less, so a
//! point of a run of digits as wide as 0.4 of the font size or wider (in a monospaced font:
//! also wider than its digits) becomes the space it was ([`unmerge_digits`]).
//!
//! The image of a page goes to the model as JPEG; whatever its last bits on a given
//! processor, a request names it by the PDF, the page and the resolution, so a recorded
//! answer serves on any machine.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use pdf_oxide::elements::{PathContent, PathOperation};
use pdf_oxide::geometry::Rect;
use pdf_oxide::layout::{Color, TextChar, TextSpan};
use pdf_oxide::rendering::{render_page, RenderOptions};
use pdf_oxide::PdfDocument;

/// The resolution of the image of a scan, dots per inch: an A4 page is 1240 x 1754
/// pixels, small figures of a table stay readable, and the model takes it whole.
pub const SCAN_DPI: u32 = 150;
/// The quality of its JPEG.
pub const SCAN_JPEG_QUALITY: u8 = 85;
/// The most pixels an image of a page may have (a page of a poster is drawn smaller).
pub const SCAN_MAX_PIXELS: u64 = 4_000_000;

/// Why a PDF is not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfError(pub String);

/// The reason of a file that opens with a password alone.
pub const LOCKED: &str = "locked";

/// An open PDF.
pub struct Pdf {
    doc: PdfDocument,
    pages: usize,
}

/// One page: its number from 1 and its lines, top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub number: u32,
    pub lines: Vec<String>,
    /// The same lines with their words where the page has them, column under column (PR 6.9): a
    /// cell with nothing in it leaves its place, and a model sees whose value a number is.
    pub laid: Vec<String>,
    /// Where the words of the same lines stand (PR 6.9): the tables of the page are found by it
    /// ([`crate::tables`]).
    pub places: Vec<Place>,
    /// The lines of text on their sides, each by itself.
    pub sides: Vec<Side>,
    /// The lines drawn on it.
    pub rules: Rules,
    /// The straight strokes of its drawings, whichever way they go; only a page that is read
    /// with [`Pdf::marked`] has them (PR 8.3).
    pub strokes: Vec<Stroke>,
    /// Whether pictures take much of it: a scan with the foot of the report under it, say.
    pub picture: bool,
    /// Whether it is a picture of a sheet, and its text one that another program has recognized
    /// there and nobody sees: its figures may be wrong.
    pub recognized: bool,
    /// The sheet itself; none of a page of lines only (PR 8.3).
    pub sheet: Option<Sheet>,
}

/// The sheet of a page as it is held to be read, in the units of its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    /// How wide it is, hundredths of a millimetre.
    pub width: i32,
    /// By how many degrees, clockwise, a picture of the page ([`Pdf::leaf`]) is turned to be
    /// read: a table may be printed lying on a standing sheet.
    pub turn: i32,
}

/// A line of text on its side, and where it is from its top to its bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    pub word: Word,
    pub top: i32,
    pub bottom: i32,
}

/// A straight line drawn on a page, in hundredths of the size of its print.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    /// How far down a lying one is, how far to the right a standing one.
    pub at: i32,
    pub from: i32,
    pub to: i32,
}

/// The lines a page draws: the borders of its tables among them (PR 6.9).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub lying: Vec<Rule>,
    pub standing: Vec<Rule>,
}

/// A straight stroke of a drawing: its ends, each as far to the right and down as it is, in
/// hundredths of the size of the print of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    pub from: (i32, i32),
    pub to: (i32, i32),
}

/// Where a line stands on its page, and its words in it. All in hundredths of the size of the
/// print of the page, so that what is near does not depend on it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// How far down it is.
    pub y: i32,
    pub words: Vec<Word>,
}

/// A word of a line from its left edge to its right one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub from: i32,
    pub to: i32,
    pub text: String,
    /// Whether it is turned on its side: then it is a whole line of its cell, and `from` and
    /// `to` are the sides of that line.
    pub turned: Turned,
}

/// How a word lies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Turned {
    #[default]
    No,
    /// It is read from below, and the next line is on its right.
    Up,
    /// It is read from above, and the next line is on its left.
    Down,
}

impl Page {
    /// A page of `lines` of which nobody knows where their words stand.
    pub fn of_lines(number: u32, lines: Vec<String>) -> Page {
        Page {
            number,
            laid: lines.clone(),
            lines,
            places: Vec::new(),
            sides: Vec::new(),
            rules: Rules::default(),
            strokes: Vec::new(),
            picture: false,
            recognized: false,
            sheet: None,
        }
    }

    /// A page without any text: a scan, or a drawing.
    pub fn scan(&self) -> bool {
        self.lines.is_empty()
    }
}

#[cfg(test)]
impl Page {
    /// A page for a test as it is drawn here: a sign is 40 wide and a line 120 high; `|`, and `-`
    /// and `+` in a line of nothing else, are drawn lines.
    pub(crate) fn drawn(number: u32, art: &str) -> Page {
        const WIDE: i32 = 40;
        const HIGH: i32 = 120;
        let mut page = Page::of_lines(number, Vec::new());
        for (row, line) in art.lines().enumerate() {
            let y = row as i32 * HIGH;
            let signs: Vec<char> = line.chars().collect();
            let bare = line.contains("--") && signs.iter().all(|c| "+-| ".contains(*c));
            let mut standing = |i: usize| {
                let (at, half) = (i as i32 * WIDE + WIDE / 2, HIGH / 2);
                let own = page.rules.standing.iter_mut();
                let over = own.rev().find(|r| r.at == at && r.to >= y - half);
                match over {
                    Some(r) => r.to = y + half,
                    None => page.rules.standing.push(Rule {
                        at,
                        from: y - half,
                        to: y + half,
                    }),
                }
            };
            let drawn = |c: &char| *c == '|' || (bare && *c == '+');
            let own = (0..signs.len()).filter(|i| drawn(&signs[*i]));
            own.for_each(&mut standing);
            let mut i = 0;
            let mut words = Vec::new();
            while i < signs.len() {
                let from = i as i32 * WIDE;
                let run = |of: &dyn Fn(char) -> bool| {
                    let more = signs[i..].iter().take_while(|c| of(**c)).count();
                    (i + more, from + more as i32 * WIDE)
                };
                if " |".contains(signs[i]) {
                    i += 1;
                } else if bare {
                    let (next, to) = run(&|c| "+-".contains(c));
                    page.rules.lying.push(Rule { at: y, from, to });
                    i = next;
                } else {
                    let (next, to) = run(&|c| c != ' ' && c != '|');
                    words.push(Word {
                        from,
                        to,
                        text: signs[i..next].iter().collect(),
                        turned: Turned::No,
                    });
                    i = next;
                }
            }
            if !words.is_empty() {
                let text: Vec<&str> = words.iter().map(|w: &Word| &w.text[..]).collect();
                page.lines.push(text.join(" "));
                page.laid.push(line.to_string());
                page.places.push(Place { y, words });
            }
        }
        page
    }
}

/// `f` with a panic of the reader turned into an error: a broken file must not take the
/// program down.
fn guarded<T>(what: &str, f: impl FnOnce() -> Result<T, String>) -> Result<T, PdfError> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(PdfError(format!("{what}: {e}"))),
        Err(_) => Err(PdfError(format!("{what}: the reader failed"))),
    }
}

/// Opens a PDF from its bytes.
pub fn open(bytes: &[u8]) -> Result<Pdf, PdfError> {
    let data = bytes.to_vec();
    let doc = guarded("open", || {
        PdfDocument::from_bytes(data).map_err(|e| e.to_string())
    })?;
    let pages = guarded("pages", || doc.page_count().map_err(|e| e.to_string()))?;
    // Without its password the pages of a locked file are read as empty.
    let locked = doc.is_encrypted() && !doc.is_authenticated();
    if locked && !doc.authenticate(b"").unwrap_or(false) {
        return Err(PdfError(LOCKED.to_string()));
    }
    Ok(Pdf { doc, pages })
}

/// The digits of Thai, Arabic, Hindi and other print, and the wide ones and wide letters among
/// Chinese signs, as those the rest of the program knows; letter by letter, so that every letter
/// keeps its place.
fn plain(text: &str) -> String {
    const DIGITS: [u32; 9] = [
        0x660, 0x6f0, 0x966, 0x9e6, 0xe50, 0xed0, 0x1040, 0x17e0, 0xff10,
    ];
    let one = |c: char| -> char {
        let code = c as u32;
        let digit = DIGITS
            .iter()
            .find(|zero| (**zero..**zero + 10).contains(&code));
        let digit = digit.and_then(|zero| char::from_digit(code - zero, 10));
        let wide = |code: u32| char::from_u32(code - 0xfee0);
        let letter =
            ('\u{ff21}'..='\u{ff3a}').contains(&c) || ('\u{ff41}'..='\u{ff5a}').contains(&c);
        let sign = "\u{ff05}\u{ff0b}\u{ff0d}\u{ff0e}\u{ff0f}\u{ff1c}\u{ff1d}\u{ff1e}".contains(c);
        let wide = (letter || sign).then(|| wide(code)).flatten();
        match c {
            '\u{66b}' => '.',
            '\u{66c}' => ',',
            _ => digit.or(wide).unwrap_or(c),
        }
    };
    text.chars().map(one).collect()
}

/// One span: the middle of its box (y up), its left and right edges, its height, its text, and
/// how wide each of its characters is, as far as the file tells.
struct Span {
    yc: f32,
    x0: f32,
    x1: f32,
    h: f32,
    /// The size of its print.
    size: f32,
    text: String,
    widths: Vec<f32>,
    turned: Turned,
}

impl Span {
    /// Whether a space parts it from what ends at `x1`.
    fn apart(&self, x1: f32) -> bool {
        self.x0 - x1 > 0.15 * self.h.max(1.0)
    }

    /// Its words with their edges. A file that does not tell the widths of the characters gets
    /// them all alike.
    fn words(&self) -> Vec<(f32, f32, String)> {
        if self.turned != Turned::No {
            return vec![(self.x0, self.x1, self.text.clone())];
        }
        let chars: Vec<char> = self.text.chars().collect();
        let told: f32 = self.widths.iter().sum();
        let known = self.widths.len() == chars.len() && told > 0.0;
        let width = |i: usize| if known { self.widths[i] } else { 1.0 };
        let all = if known { told } else { chars.len() as f32 };
        let scale = (self.x1 - self.x0) / all.max(1e-3);
        let mut out: Vec<(f32, f32, String)> = Vec::new();
        let (mut x, mut open) = (self.x0, false);
        for (i, c) in chars.into_iter().enumerate() {
            let to = x + width(i) * scale;
            if c.is_whitespace() {
                open = false;
            } else if let Some(w) = out.last_mut().filter(|_| open) {
                w.1 = to;
                w.2.push(c);
            } else {
                out.push((x, to, c.to_string()));
                open = true;
            }
            x = to;
        }
        out
    }
}

/// A line of text on its side: how far to the right it stands, and its letters from below, each
/// with where it begins and ends.
struct SideLine {
    x: f32,
    size: f32,
    way: Turned,
    letters: Vec<(f32, f32, char)>,
}

/// Two letters of such a line further apart than this are of two words, and further than this
/// of two lines, sizes of its print.
const SIDE_SPACE: f32 = 0.15;
const SIDE_GAP: f32 = 0.6;

impl SideLine {
    /// A span across a sheet that is printed lying: held to be read, it is on its side. `up` is
    /// how the sheet itself is read.
    fn across(s: &TextSpan, up: bool) -> SideLine {
        let chars = s.text.chars().count().max(1);
        let told = s.char_widths.len() == chars;
        let back = s.rotation_degrees.abs() > 135.0;
        let mut x = s.bbox.x;
        let mut letters: Vec<(f32, f32, char)> = Vec::new();
        for (i, c) in s.text.chars().enumerate() {
            let wide = if told {
                s.char_widths[i]
            } else {
                s.bbox.width / chars as f32
            };
            let to = if back { x - wide } else { x + wide };
            let (a, b) = (x.min(to), x.max(to));
            letters.push(if up { (-b, -a, c) } else { (a, b, c) });
            x = to;
        }
        letters.sort_by(|a, b| a.0.total_cmp(&b.0));
        SideLine {
            x: if up { s.bbox.y } else { -s.bbox.y },
            size: if s.font_size > 0.0 {
                s.font_size
            } else {
                s.bbox.height
            },
            way: if up == back { Turned::Up } else { Turned::Down },
            letters,
        }
    }

    /// Its letters as they are read, each with where it begins and ends on that way.
    fn read(&self) -> Vec<(f32, f32, char)> {
        match self.way {
            Turned::Down => self
                .letters
                .iter()
                .rev()
                .map(|(a, b, c)| (-b, -a, *c))
                .collect(),
            _ => self.letters.clone(),
        }
    }

    /// Its words, each with its letters.
    fn words(&self) -> Vec<Vec<(f32, f32, char)>> {
        let mut out: Vec<Vec<(f32, f32, char)>> = vec![Vec::new()];
        for (from, to, c) in self.read() {
            let last = out.last().and_then(|w| w.last()).map(|(_, to, _)| *to);
            let apart = last.is_some_and(|last| from - last > SIDE_SPACE * self.size);
            if c.is_whitespace() || apart {
                out.push(Vec::new());
            }
            if !c.is_whitespace() {
                out.last_mut()
                    .expect("there is one always")
                    .push((from, to, c));
            }
        }
        out.retain(|w| !w.is_empty());
        out
    }

    fn text(&self) -> String {
        let word = |w: &Vec<(f32, f32, char)>| w.iter().map(|(_, _, c)| *c).collect::<String>();
        self.words().iter().map(word).collect::<Vec<_>>().join(" ")
    }

    /// Where it begins and ends, from below.
    fn ends(&self) -> (f32, f32) {
        let first = self.letters.first().map_or(0.0, |(from, _, _)| *from);
        (first, self.letters.last().map_or(first, |(_, to, _)| *to))
    }

    /// Its sides, from the left: a line that is read from below stands on its right one.
    fn sides(&self) -> (f32, f32) {
        let (over, under) = (0.75 * self.size, 0.2 * self.size);
        match self.way {
            Turned::Down => (self.x - under, self.x + over),
            _ => (self.x - over, self.x + under),
        }
    }

    /// The line as one word of a line of the page.
    fn turned(&self) -> Span {
        let (x0, x1) = self.sides();
        Span {
            yc: self.ends().0 + self.size / 2.0,
            x0,
            x1,
            h: self.size,
            size: self.size,
            text: self.text(),
            widths: Vec::new(),
            turned: self.way,
        }
    }

    /// The words of a line of a sheet that is printed lying, as they are read.
    fn upright(&self) -> Vec<Span> {
        let line = if self.way == Turned::Down {
            self.x
        } else {
            -self.x
        };
        let word = |w: Vec<(f32, f32, char)>| Span {
            yc: line + 0.3 * self.size,
            x0: w[0].0,
            x1: w[w.len() - 1].1,
            h: self.size,
            size: self.size,
            text: w.iter().map(|(_, _, c)| *c).collect(),
            widths: w.iter().map(|(from, to, _)| to - from).collect(),
            turned: Turned::No,
        };
        self.words().into_iter().map(word).collect()
    }
}

/// The lines on their sides as lines of the page: those beside one another are one, where the
/// lowest of them ends. What stands beside all other text (the stamps in the margin of a
/// drawing) is apart from the headings of a table.
fn in_rows(sides: &[SideLine], rows: &[Vec<Span>]) -> Vec<Vec<Span>> {
    let left = rows
        .iter()
        .flatten()
        .map(|s| s.x0)
        .fold(f32::INFINITY, f32::min);
    let right = rows
        .iter()
        .flatten()
        .map(|s| s.x1)
        .fold(f32::NEG_INFINITY, f32::max);
    let mut out: Vec<(bool, (f32, f32), Vec<Span>)> = Vec::new();
    for l in sides {
        let (s, (from, to)) = (l.turned(), l.ends());
        let inside = s.x0 >= left - s.size && s.x1 <= right + s.size;
        let beside = |(own, of, _): &&mut (bool, (f32, f32), Vec<Span>)| {
            *own == inside && from < of.1 && to > of.0
        };
        match out.iter_mut().find(beside) {
            Some((_, of, all)) => {
                *of = (of.0.min(from), of.1.max(to));
                all.push(s);
            }
            None => out.push((inside, (from, to), vec![s])),
        }
    }
    let row = |(_, (low, _), mut all): (bool, (f32, f32), Vec<Span>)| {
        for s in &mut all {
            s.yc = low + s.size / 2.0;
        }
        all.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        all
    };
    out.into_iter().map(row).collect()
}

/// What is printed smaller than this beside other print is raised, sizes of that.
const RAISED: f32 = 0.78;

/// Where a raised sign goes: into which span, and where in it.
#[derive(Clone, Copy, PartialEq)]
enum Raised {
    Before(usize),
    /// In place of its blank with this number: `m /h` with a 3 over the blank.
    In(usize, usize),
    After(usize),
}

/// The spans with the raised numbers written as such, each in the span it belongs to: files put
/// them on the line itself, or a little over it.
fn raised(all: Vec<Span>) -> Vec<Span> {
    let sign = |c: char| match c {
        '0'..='9' => "\u{2070}\u{b9}\u{b2}\u{b3}\u{2074}\u{2075}\u{2076}\u{2077}\u{2078}\u{2079}"
            .chars()
            .nth(c as usize - '0' as usize),
        ',' => Some(c),
        'o' | '\u{ba}' | '\u{b0}' => Some('\u{b0}'),
        _ => None,
    };
    let as_raised = |s: &Span| -> Option<String> {
        let text = s.text.trim();
        let short = (1..4).contains(&text.chars().count());
        text.chars()
            .map(sign)
            .collect::<Option<String>>()
            .filter(|_| short)
    };
    let place = |s: &Span| -> Option<Raised> {
        let near = |o: &Span| {
            let (low, high) = (o.yc - 0.75 * o.h, o.yc + 1.1 * o.h);
            s.size <= RAISED * o.size && s.yc > low && s.yc < high && !o.text.trim().is_empty()
        };
        let gap = 0.35 * s.size.max(1.0);
        let find = |of: &dyn Fn(&Span) -> bool| all.iter().position(|o| near(o) && of(o));
        // The degrees of `\u{b0}C` stand before what they are of.
        if s.text.trim().chars().all(|c| !c.is_ascii_digit()) {
            return find(&|o| (o.x0 - s.x1).abs() < gap).map(Raised::Before);
        }
        let blank = |o: &Span| -> Option<usize> {
            if o.widths.len() != o.text.chars().count() || s.x0 < o.x0 || s.x0 > o.x1 {
                return None;
            }
            let mut x = o.x0;
            o.text
                .chars()
                .zip(&o.widths)
                .enumerate()
                .find_map(|(k, (c, w))| {
                    let at = x;
                    x += w;
                    (k > 0 && c.is_whitespace() && (at - s.x0).abs() < gap).then_some(k)
                })
        };
        find(&|o| (s.x0 - o.x1).abs() < gap)
            .map(Raised::After)
            .or_else(|| {
                let i = find(&|o| blank(o).is_some())?;
                blank(&all[i]).map(|k| Raised::In(i, k))
            })
    };
    let mut marks: Vec<(usize, Raised, String)> = all
        .iter()
        .enumerate()
        .filter_map(|(i, s)| Some((i, place(s)?, as_raised(s)?)))
        .collect();
    // The later blanks of a span first: the number of the others stays what it is.
    marks.sort_by_key(|(_, to, _)| match to {
        Raised::In(_, k) => std::cmp::Reverse(*k),
        _ => std::cmp::Reverse(0),
    });
    let mut all = all;
    for (_, to, text) in &marks {
        let (Raised::Before(i) | Raised::In(i, _) | Raised::After(i)) = *to;
        let o = &mut all[i];
        let of_letter = o.widths.len() == o.text.chars().count();
        let letters: Vec<char> = o.text.chars().collect();
        let end = letters
            .iter()
            .rposition(|c| !c.is_whitespace())
            .map_or(0, |k| k + 1);
        let (from, to) = match *to {
            Raised::Before(_) => (0, 0),
            Raised::In(_, k) if k < end => (k, k + 1),
            _ => (end, letters.len()),
        };
        o.text = letters[..from]
            .iter()
            .copied()
            .chain(text.chars())
            .chain(letters[to..].iter().copied())
            .collect();
        if of_letter {
            o.widths
                .splice(from..to, text.chars().map(|_| 0.3 * o.size));
        } else {
            o.widths.clear();
        }
    }
    let gone: Vec<usize> = marks.iter().map(|m| m.0).collect();
    let kept = all
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !gone.contains(i));
    kept.map(|(_, s)| s).collect()
}

/// The spans with the last figures of numbers that a narrow column has broken off, each again at
/// its own number. Where the rows of a table are of a fixed height the figure falls onto the
/// number of the next row and nobody sees it: `57.9` is printed, and its `8` stands on the `57.7`
/// below, which it is no part of. Under the last row it stands on nothing, and is told by its
/// place: that of the others of its column.
fn wrapped(all: Vec<Span>) -> Vec<Span> {
    let figures = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
    let part = |s: &Span| s.text.trim().len() < 3 && figures(s.text.trim());
    let number = |s: &Span| {
        let t = s.text.trim();
        t.contains('.') && t.len() > 2 && figures(&t.replace('.', ""))
    };
    // Inside `o`, to its left and to its right.
    let within = |s: &Span, o: &Span| o.x0 < s.x0 && s.x0 + 0.6 * (s.x1 - s.x0) < o.x1;
    let above = |s: &Span| -> Option<usize> {
        let over = |o: &Span| {
            let up = o.yc - s.yc;
            number(o) && up > 0.6 * o.h && up < 1.7 * o.h && within(s, o)
        };
        let over = all.iter().enumerate().filter(|(_, o)| over(o));
        over.min_by(|a, b| a.1.yc.total_cmp(&b.1.yc))
            .map(|(i, _)| i)
    };
    let (mut to, mut alone) = (Vec::new(), Vec::new());
    for (i, s) in all.iter().enumerate().filter(|(_, s)| part(s)) {
        let on = |o: &Span| number(o) && (o.yc - s.yc).abs() < 0.4 * o.h && within(s, o);
        match (all.iter().any(on), above(s)) {
            (true, Some(a)) => to.push((i, a)),
            (false, Some(a)) => alone.push((i, a)),
            _ => {}
        }
    }
    let place = |(i, a): (usize, usize)| (all[i].x0, all[a].x0, all[a].yc - all[i].yc);
    let sure: Vec<(f32, f32, f32)> = to.iter().map(|p| place(*p)).collect();
    let alike = |p: (usize, usize)| {
        let (x, of, up) = place(p);
        let same = |s: &&(f32, f32, f32)| {
            (s.0 - x).abs() < 0.6 && (s.1 - of).abs() < 0.6 && (s.2 - up).abs() < 0.6
        };
        sure.iter().filter(same).count() > 1
    };
    to.extend(alone.into_iter().filter(|p| alike(*p)));
    let mut all = all;
    for (from, a) in &to {
        let figures = all[*from].text.trim().to_string();
        let o = &mut all[*a];
        let of_letter = o.widths.len() == o.text.chars().count();
        o.text.truncate(o.text.trim_end().len());
        o.widths.truncate(o.text.chars().count());
        for c in figures.chars() {
            o.text.push(c);
            o.widths.push(0.0);
        }
        if !of_letter {
            o.widths.clear();
        }
    }
    let gone: Vec<usize> = to.iter().map(|(i, _)| *i).collect();
    let kept = all
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !gone.contains(i));
    kept.map(|(_, s)| s).collect()
}

/// The signs a letter of Thai has above or below it take no place of their own.
fn width(text: &str) -> usize {
    let takes =
        |c: &char| !matches!(c, '\u{0e31}' | '\u{0e34}'..='\u{0e3a}' | '\u{0e47}'..='\u{0e4e}');
    text.chars().filter(takes).count()
}

/// How the places on a page become places in a line of text.
struct Grid {
    /// The left edge of what is printed.
    left: f32,
    /// What one letter takes, about.
    letter: f32,
    /// The size of the print of most of it.
    size: f32,
}

/// The widest gap kept in a laid line, letters.
const GAP_MAX: usize = 60;

impl Grid {
    fn of(rows: &[Vec<Span>]) -> Grid {
        let all = || rows.iter().flatten().filter(|s| s.turned == Turned::No);
        let mut letters: Vec<f32> = all()
            .filter(|s| width(&s.text) > 1)
            .map(|s| (s.x1 - s.x0) / width(&s.text) as f32)
            .filter(|w| *w > 0.0)
            .collect();
        letters.sort_by(f32::total_cmp);
        let middle = letters.get(letters.len() / 2).copied();
        let mut sizes: Vec<(f32, usize)> = all().map(|s| (s.size, width(&s.text))).collect();
        sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = sizes.iter().map(|(_, n)| n).sum::<usize>() / 2;
        let mut so_far = 0;
        let mut sizes = sizes.into_iter();
        let size = sizes.find(|(_, n)| {
            so_far += n;
            so_far > half
        });
        let left = rows.iter().flatten().map(|s| s.x0);
        Grid {
            left: left.fold(f32::INFINITY, f32::min).min(1e6),
            letter: middle.unwrap_or(5.0).max(1.0),
            size: size.map_or(10.0, |(s, _)| s).max(1.0),
        }
    }

    /// The words of a row where they stand.
    fn lay(&self, row: &[Span]) -> String {
        let mut out = String::new();
        // The place in the line, and where the span before ended; whether a space ended it.
        let (mut at, mut last, mut open) = (0usize, None, false);
        for s in row {
            let place = ((s.x0 - self.left) / self.letter).round().max(0.0) as usize;
            let gap = place.saturating_sub(at).min(GAP_MAX);
            let text = s.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let gap = match last {
                None => gap,
                // A gap of two letters and more is one between columns.
                Some(x1) if s.x0 - x1 > 2.0 * self.letter => gap.max(2),
                Some(_) if s.turned != Turned::No => 1,
                Some(x1) => usize::from(open || s.apart(x1) || s.text.starts_with(' ')),
            };
            out.extend(std::iter::repeat_n(' ', gap));
            out.push_str(&text);
            at += gap + width(&text);
            last = Some(s.x1);
            open = s.text.ends_with(' ');
        }
        out.trim_end().to_string()
    }

    /// The words of a row with their places.
    fn place(&self, row: &[Span]) -> Place {
        let at = |x: f32| ((x - self.left) / self.size * 100.0).round() as i32;
        let mut words: Vec<Word> = Vec::new();
        let mut last: Option<&Span> = None;
        for s in row {
            // A span may break off within a word.
            let whole = last.is_some_and(|l| !s.apart(l.x1) && !l.text.ends_with(' '));
            let whole = whole && s.turned == Turned::No;
            let mut goes_on = whole && !s.text.starts_with(' ');
            for (from, to, text) in s.words() {
                match words.last_mut().filter(|_| goes_on) {
                    Some(w) => {
                        w.to = w.to.max(at(to));
                        w.text.push_str(&text);
                    }
                    None => words.push(Word {
                        from: at(from),
                        to: at(to),
                        text,
                        turned: s.turned,
                    }),
                }
                goes_on = false;
            }
            last = Some(s);
        }
        let down = |s: &Span| (-s.yc / self.size * 100.0).round() as i32;
        Place {
            y: row.first().map_or(0, down),
            words,
        }
    }
}

/// The dots of an inch of a page that a person looks at, and how well it is kept.
const LEAF_DPI: u32 = 130;
const LEAF_JPEG_QUALITY: u8 = 75;
/// Pictures that take more of a sheet than this are what it is for, and one that takes so much is
/// a picture of the whole of it.
const PICTURE: f32 = 0.4;
const WHOLE: f32 = 0.6;
/// What is thinner than this is a line and no box, points.
const THIN: f32 = 2.5;
/// Lines nearer to one another than this are one, points: a border may be drawn twice.
const SAME: f32 = 1.5;
/// Parts of a line no further apart than this are one, points.
const JOINED: f32 = 3.0;
/// A stroke shorter than this is a dash or a mark of a scale, points.
const STROKE: f32 = 9.0;

impl Grid {
    /// A line of text on its side by itself.
    fn side(&self, l: &SideLine) -> Side {
        let hundredths = |v: f32| (v / self.size * 100.0).round() as i32;
        let ((x0, x1), (from, to)) = (l.sides(), l.ends());
        Side {
            word: Word {
                from: hundredths(x0 - self.left),
                to: hundredths(x1 - self.left),
                text: l.text(),
                turned: l.way,
            },
            top: hundredths(-to),
            bottom: hundredths(-from),
        }
    }

    /// The straight strokes of what the page draws, as they are drawn.
    fn strokes(
        &self,
        paths: &[PathContent],
        place: &dyn Fn(f32, f32) -> (f32, f32),
    ) -> Vec<Stroke> {
        let mut out = Vec::new();
        let hundredths = |v: f32| (v / self.size * 100.0).round() as i32;
        let mut put = |a: (f32, f32), b: (f32, f32)| {
            let ((ax, ay), (bx, by)) = (place(a.0, a.1), place(b.0, b.1));
            if (ax - bx).abs().max((ay - by).abs()) >= STROKE {
                let end = |x: f32, y: f32| (hundredths(x - self.left), hundredths(-y));
                out.push(Stroke {
                    from: end(ax, ay),
                    to: end(bx, by),
                });
            }
        };
        let drawn = |p: &&PathContent| {
            p.stroke_color
                .as_ref()
                .is_some_and(|c| c.r + c.g + c.b < 2.85)
        };
        for p in paths.iter().filter(drawn) {
            let (mut start, mut last) = ((0.0, 0.0), None);
            for op in &p.operations {
                match *op {
                    PathOperation::MoveTo(x, y) => {
                        start = (x, y);
                        last = Some(start);
                    }
                    PathOperation::LineTo(x, y) => {
                        if let Some(from) = last {
                            put(from, (x, y));
                        }
                        last = Some((x, y));
                    }
                    PathOperation::CurveTo(.., x, y) => last = Some((x, y)),
                    PathOperation::ClosePath => {
                        if let Some(from) = last {
                            put(from, start);
                        }
                    }
                    PathOperation::Rectangle(..) => {}
                }
            }
        }
        out
    }

    /// The straight lines of what the page draws: strokes along the page and across it, thin
    /// boxes that are filled, and the sides of boxes. `place` says where a point of the page
    /// is on the sheet as it is read.
    fn rules(&self, paths: &[PathContent], place: &dyn Fn(f32, f32) -> (f32, f32)) -> Rules {
        let mut lying: Vec<(f32, f32, f32)> = Vec::new();
        let mut standing: Vec<(f32, f32, f32)> = Vec::new();
        let mut put = |a: (f32, f32), b: (f32, f32)| {
            let ((ax, ay), (bx, by)) = (place(a.0, a.1), place(b.0, b.1));
            let (w, h) = ((ax - bx).abs(), (ay - by).abs());
            if h <= THIN && w > THIN {
                lying.push((-(ay + by) / 2.0, ax.min(bx), ax.max(bx)));
            } else if w <= THIN && h > THIN {
                standing.push(((ax + bx) / 2.0, (-ay).min(-by), (-ay).max(-by)));
            }
        };
        let seen = |c: &Option<Color>| c.as_ref().is_some_and(|c| c.r + c.g + c.b < 2.85);
        for p in paths {
            let (stroke, fill) = (seen(&p.stroke_color), seen(&p.fill_color));
            // The box of a figure made of lines, when it is filled.
            let mut figure: Vec<(f32, f32)> = Vec::new();
            let mut start = (0.0, 0.0);
            let closed = |figure: &mut Vec<(f32, f32)>, put: &mut dyn FnMut(_, _)| {
                let x = || figure.iter().map(|p| p.0);
                let y = || figure.iter().map(|p| p.1);
                let (x0, x1) = (x().fold(f32::MAX, f32::min), x().fold(f32::MIN, f32::max));
                let (y0, y1) = (y().fold(f32::MAX, f32::min), y().fold(f32::MIN, f32::max));
                if fill && !stroke && figure.len() > 2 && (x1 - x0 <= THIN || y1 - y0 <= THIN) {
                    put((x0, y0), (x1, y1));
                }
                figure.clear();
            };
            for op in &p.operations {
                match *op {
                    PathOperation::MoveTo(x, y) => {
                        closed(&mut figure, &mut put);
                        start = (x, y);
                        figure.push(start);
                    }
                    PathOperation::LineTo(x, y) => {
                        if let Some(from) = figure.last().filter(|_| stroke) {
                            put(*from, (x, y));
                        }
                        figure.push((x, y));
                    }
                    PathOperation::CurveTo(.., x, y) => figure.push((x, y)),
                    PathOperation::ClosePath => {
                        if let Some(from) = figure.last().filter(|_| stroke) {
                            put(*from, start);
                        }
                    }
                    PathOperation::Rectangle(x, y, w, h) => {
                        let (a, b) = ((x, y), (x + w, y + h));
                        if w.abs() <= THIN || h.abs() <= THIN {
                            put(a, b);
                        } else if stroke {
                            let (c, d) = ((x + w, y), (x, y + h));
                            for (from, to) in [(a, c), (c, b), (b, d), (d, a)] {
                                put(from, to);
                            }
                        }
                    }
                }
            }
            closed(&mut figure, &mut put);
        }
        let hundredths = |v: f32| (v / self.size * 100.0).round() as i32;
        let joined = |mut all: Vec<(f32, f32, f32)>, at: f32, from: f32| -> Vec<Rule> {
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut out = Vec::new();
            let mut first = 0;
            while first < all.len() {
                let near = |r: &&(f32, f32, f32)| r.0 - all[first].0 <= SAME;
                let len = all[first..].iter().take_while(near).count();
                let mut same = all[first..first + len].to_vec();
                first += len;
                same.sort_by(|a, b| a.1.total_cmp(&b.1));
                let mut one = same[0];
                for r in &same[1..] {
                    if r.1 - one.2 <= JOINED {
                        one.2 = one.2.max(r.2);
                    } else {
                        out.push(one);
                        one = *r;
                    }
                }
                out.push(one);
            }
            let rule = |(p, a, b): (f32, f32, f32)| Rule {
                at: hundredths(p - at),
                from: hundredths(a - from),
                to: hundredths(b - from),
            };
            out.into_iter().map(rule).collect()
        };
        Rules {
            lying: joined(lying, 0.0, self.left),
            standing: joined(standing, self.left, 0.0),
        }
    }
}

impl Pdf {
    /// The number of pages.
    pub fn page_count(&self) -> usize {
        self.pages
    }

    /// The lines of page `index` (from 0), top to bottom; none for a page without text.
    pub fn lines(&self, index: usize) -> Result<Vec<String>, PdfError> {
        Ok(self.page(index)?.lines)
    }

    /// Page `index` (from 0).
    pub fn page(&self, index: usize) -> Result<Page, PdfError> {
        self.read(index, false)
    }

    /// Page `index` (from 0) with the raised signs told apart (PR 8.3): `m\u{b3}/h`, `50%\u{b2}`, `Cooling\u{b9}`.
    /// The number of a note is then no digit of what it stands after.
    pub fn marked(&self, index: usize) -> Result<Page, PdfError> {
        self.read(index, true)
    }

    fn read(&self, index: usize, marked: bool) -> Result<Page, PdfError> {
        let what = format!("page {}", index + 1);
        let mut spans = guarded(&what, || {
            self.doc.extract_spans(index).map_err(|e| e.to_string())
        })?;
        for s in &mut spans {
            s.text = plain(&s.text);
        }
        let spans = spans;
        // The letters of text by the way it lies: upright, on its side, upside down.
        let quarter = |degrees: f32| (degrees / 90.0).round() as i32 & 1;
        let letters = |on_side: i32| -> usize {
            let of = spans
                .iter()
                .filter(|s| quarter(s.rotation_degrees) == on_side);
            of.map(|s| s.text.trim().chars().count()).sum()
        };
        let lines = match letters(1) {
            0 => Vec::new(),
            _ => self.lines_on_side(index, &spans)?,
        };
        let on_side = letters(1) > letters(0);
        let up = lines.iter().filter(|l| l.way == Turned::Up).count() * 2 >= lines.len();
        // A sheet that is printed lying is read as it is held to be read.
        let place = |x: f32, y: f32| match (on_side, up) {
            (false, _) => (x, y),
            (true, true) => (y, -x),
            (true, false) => (-y, x),
        };
        let upright = spans.iter().filter(|s| quarter(s.rotation_degrees) == 0);
        let upright = upright.map(|s| Span {
            yc: s.bbox.y + s.bbox.height / 2.0,
            x0: s.bbox.x,
            x1: s.bbox.x + s.bbox.width,
            h: s.bbox.height,
            size: if s.font_size > 0.0 {
                s.font_size
            } else {
                s.bbox.height
            },
            text: unmerge_digits(&s.text, &s.char_widths, s.font_size, s.is_monospace),
            widths: s.char_widths.clone(),
            turned: Turned::No,
        });
        let (mut v, sides): (Vec<Span>, Vec<SideLine>) = match on_side {
            false => (upright.collect(), lines),
            true => {
                let across = spans.iter().filter(|s| quarter(s.rotation_degrees) == 0);
                let across = across.filter(|s| !s.text.trim().is_empty());
                let words = lines.iter().flat_map(SideLine::upright).collect();
                (words, across.map(|s| SideLine::across(s, up)).collect())
            }
        };
        if marked {
            v = wrapped(raised(v));
        }
        v.sort_by(|a, b| b.yc.total_cmp(&a.yc).then(a.x0.total_cmp(&b.x0)));
        let mut rows: Vec<Vec<Span>> = Vec::new();
        for s in v {
            match rows.last_mut() {
                Some(r) if (r[0].yc - s.yc).abs() < 0.5 * r[0].h.max(s.h).max(1.0) => r.push(s),
                _ => rows.push(vec![s]),
            }
        }
        for r in in_rows(&sides, &rows) {
            let at = rows.iter().position(|o| o[0].yc < r[0].yc);
            rows.insert(at.unwrap_or(rows.len()), r);
        }
        for r in &mut rows {
            r.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        }
        let grid = Grid::of(&rows);
        let mut page = Page::of_lines(index as u32 + 1, Vec::new());
        page.sheet = self.sheet(index, &grid, on_side, up, &place);
        let (sheet, pictures) = self.pictures(index);
        let area = |b: &Rect| (b.width * b.height).abs();
        page.picture = pictures.iter().map(area).sum::<f32>() > PICTURE * sheet;
        let whole = pictures.iter().rfind(|b| area(b) > WHOLE * sheet);
        page.recognized = self.is_recognized(index, &spans, whole);
        for r in &rows {
            let mut out = String::new();
            let mut last: Option<f32> = None;
            for s in r {
                let apart = |x1| s.apart(x1) || s.turned != Turned::No;
                if last.is_some_and(apart) && !out.ends_with(' ') {
                    out.push(' ');
                }
                out.push_str(&s.text);
                last = Some(s.x1);
            }
            let line = out.split_whitespace().collect::<Vec<_>>().join(" ");
            if !line.is_empty() {
                page.lines.push(line);
                page.laid.push(grid.lay(r));
                page.places.push(grid.place(r));
            }
        }
        if !page.places.is_empty() {
            page.sides = sides.iter().map(|l| grid.side(l)).collect();
            // A page whose drawing cannot be read has no lines but those of its words.
            let paths = guarded(&what, || {
                self.doc.extract_paths(index).map_err(|e| e.to_string())
            });
            let paths = paths.unwrap_or_default();
            page.rules = grid.rules(&paths, &place);
            if marked {
                page.strokes = grid.strokes(&paths, &place);
            }
        }
        Ok(page)
    }

    /// The sheet of a page whose words `grid` places, held as `place` has it.
    fn sheet(
        &self,
        index: usize,
        grid: &Grid,
        on_side: bool,
        up: bool,
        place: &dyn Fn(f32, f32) -> (f32, f32),
    ) -> Option<Sheet> {
        let read = guarded(&format!("page {}", index + 1), || {
            let seen = self
                .doc
                .get_page_visible_box(index)
                .map_err(|e| e.to_string())?;
            let turned = self
                .doc
                .get_page_rotation(index)
                .map_err(|e| e.to_string())?;
            Ok((seen, turned))
        });
        let ((x0, y0, x1, y1), turned) = read.ok()?;
        // Of a sheet that is shown upside down the reader gives upright words where they are seen.
        let held = match (on_side, up) {
            (false, _) if turned == 180 => 180,
            (false, _) => 0,
            (true, true) => 90,
            (true, false) => 270,
        };
        let ((ax, ay), (bx, by)) = (place(x0, y0), place(x1, y1));
        let hundredths = |v: f32| (v / grid.size * 100.0).round() as i32;
        let out = Sheet {
            left: hundredths(ax.min(bx) - grid.left),
            top: hundredths(-ay.max(by)),
            right: hundredths(ax.max(bx) - grid.left),
            bottom: hundredths(-ay.min(by)),
            width: ((ax - bx).abs() * 2540.0 / 72.0).round() as i32,
            turn: (held - turned).rem_euclid(360),
        };
        (out.right > out.left && out.bottom > out.top).then_some(out)
    }

    /// The area of a page, and where its pictures are; none when that cannot be read.
    fn pictures(&self, index: usize) -> (f32, Vec<Rect>) {
        let read = guarded(&format!("page {}", index + 1), || {
            let sheet = self
                .doc
                .get_page_media_box(index)
                .map_err(|e| e.to_string())?;
            let (x0, y0, x1, y1) = sheet;
            let pictures = self
                .doc
                .page_image_handles(index)
                .map_err(|e| e.to_string())?;
            let pictures = pictures.iter().map(|p| p.bbox).collect();
            Ok((((x1 - x0) * (y1 - y0)).abs(), pictures))
        });
        read.unwrap_or((1.0, Vec::new()))
    }

    /// Whether nobody sees the text of a page: scanners put what they have recognized under the
    /// picture of the sheet (`over`), in a font without letters, in no colour or painted over.
    fn is_recognized(&self, index: usize, spans: &[TextSpan], over: Option<&Rect>) -> bool {
        let letters = |of: &dyn Fn(&TextSpan) -> bool| -> usize {
            spans
                .iter()
                .filter(|s| of(s))
                .map(|s| s.text.trim().chars().count())
                .sum()
        };
        let all = letters(&|_| true);
        let bare = |s: &TextSpan| {
            let font = s.font_name.to_lowercase();
            ["glyphless", "hiddenhorz", "hiddenvert"]
                .iter()
                .any(|n| font.contains(n))
        };
        if all == 0 || letters(&bare) * 2 > all {
            return all > 0;
        }
        let Some(over) = over else {
            return false;
        };
        let under = |s: &TextSpan| {
            let (x, y) = (
                s.bbox.x + s.bbox.width / 2.0,
                s.bbox.y + s.bbox.height / 2.0,
            );
            let within = |v: f32, from: f32, len: f32| {
                (from.min(from + len)..=from.max(from + len)).contains(&v)
            };
            within(x, over.x, over.width) && within(y, over.y, over.height)
        };
        if letters(&under) * 5 < all * 4 {
            return false;
        }
        let drawn = guarded(&format!("page {}", index + 1), || {
            self.doc
                .get_page_content_data(index)
                .map_err(|e| e.to_string())
        });
        let drawn = String::from_utf8_lossy(&drawn.unwrap_or_default()).into_owned();
        let words: Vec<&str> = drawn.split_ascii_whitespace().collect();
        let shows = |w: &&str| w.ends_with("Tj") || w.ends_with("TJ");
        let first = words.iter().position(shows).unwrap_or(0);
        let modes: Vec<usize> = (1..words.len()).filter(|i| words[*i] == "Tr").collect();
        let unseen = |i: &usize| ["3", "7"].contains(&words[i - 1]);
        let unseen = modes.first().is_some_and(|i| *i < first) && modes.iter().all(unseen);
        let last = |of: &str| words.iter().rposition(|w| *w == of);
        unseen || last("Do") > last("ET")
    }

    /// The lines of the text of a page that lies on its side.
    fn lines_on_side(&self, index: usize, spans: &[TextSpan]) -> Result<Vec<SideLine>, PdfError> {
        let chars = guarded(&format!("page {}", index + 1), || {
            self.doc.extract_chars(index).map_err(|e| e.to_string())
        })?;
        let on_side = |degrees: f32| (degrees / 90.0).round() as i32 & 1 == 1;
        // How wide a letter is the spans tell, and the letter after it.
        let mut widths: BTreeMap<(&str, char), f32> = BTreeMap::new();
        for s in spans.iter().filter(|s| s.font_size > 0.0) {
            for (c, w) in s.text.chars().zip(&s.char_widths) {
                widths.insert((&s.font_name, c), w / s.font_size);
            }
        }
        let mut chars: Vec<_> = chars
            .iter()
            .filter(|c| on_side(c.rotation_degrees))
            .collect();
        chars.sort_by(|a, b| a.origin_x.total_cmp(&b.origin_x));
        // The letters that stand over one another, from below.
        let mut columns: Vec<Vec<&TextChar>> = Vec::new();
        for c in chars {
            let near = |of: &&mut Vec<&TextChar>| c.origin_x - of[0].origin_x < 0.3 * c.font_size;
            match columns.last_mut().filter(near) {
                Some(of) => of.push(c),
                None => columns.push(vec![c]),
            }
        }
        for of in &mut columns {
            of.sort_by(|a, b| a.origin_y.total_cmp(&b.origin_y));
        }
        // Which way they are read the spans tell: their letters are in that order.
        let close = |t: &str| -> String { t.chars().filter(|c| !c.is_whitespace()).collect() };
        let way = |of: &Vec<&TextChar>| {
            let up: String = close(&of.iter().map(|c| c.char).collect::<String>());
            let down: String = up.chars().rev().collect();
            let near = |s: &&TextSpan| {
                let (x, size) = (of[0].origin_x, of[0].font_size);
                on_side(s.rotation_degrees) && (s.bbox.x - x).abs() < 0.5 * size
            };
            let texts = spans.iter().filter(near).map(|s| close(&s.text));
            let votes = texts.map(|t| i32::from(up.contains(&t)) - i32::from(down.contains(&t)));
            votes.sum::<i32>().signum()
        };
        let ways: Vec<i32> = columns.iter().map(way).collect();
        let most = if ways.iter().sum::<i32>() < 0 { -1 } else { 1 };
        let mut lines: Vec<SideLine> = Vec::new();
        for (of, way) in columns.into_iter().zip(ways) {
            let down = if way == 0 { most < 0 } else { way < 0 };
            let line = SideLine {
                x: of[0].origin_x,
                size: of[0].font_size.max(1.0),
                way: if down { Turned::Down } else { Turned::Up },
                letters: Vec::new(),
            };
            let mut last: Option<f32> = None;
            for (i, c) in of.iter().enumerate() {
                let next = if down { i.checked_sub(1) } else { Some(i + 1) };
                let next = next.and_then(|n| of.get(n));
                let next = next.map(|n| (n.origin_y - c.origin_y).abs() / c.font_size);
                let told = widths.get(&(&c.font_name[..], c.char)).copied();
                let wide = told.or(next.filter(|n| *n < 1.1)).unwrap_or(0.5) * c.font_size;
                let (from, to) = match down {
                    true => (c.origin_y - wide, c.origin_y),
                    false => (c.origin_y, c.origin_y + wide),
                };
                if last.is_none_or(|last| from - last > SIDE_GAP * line.size) {
                    lines.push(SideLine {
                        letters: Vec::new(),
                        ..line
                    });
                }
                let own = &mut lines.last_mut().expect("just put there").letters;
                own.push((from, to, c.char));
                last = Some(to);
            }
        }
        lines.retain(|l| l.letters.iter().any(|(_, _, c)| !c.is_whitespace()));
        Ok(lines)
    }

    /// Every page with its lines.
    pub fn pages(&self) -> Result<Vec<Page>, PdfError> {
        (0..self.pages).map(|i| self.page(i)).collect()
    }

    /// Page `index` (from 0) as a person looks at it on a screen, JPEG (PR 8.3).
    pub fn leaf(&self, index: usize) -> Result<Vec<u8>, PdfError> {
        let mut o = RenderOptions::with_dpi(LEAF_DPI).as_jpeg(LEAF_JPEG_QUALITY);
        o.max_output_pixels = SCAN_MAX_PIXELS;
        guarded(&format!("page {}", index + 1), || {
            render_page(&self.doc, index, &o)
                .map(|r| r.data)
                .map_err(|e| e.to_string())
        })
    }

    /// Page `index` (from 0) as a JPEG at [`SCAN_DPI`].
    pub fn image(&self, index: usize) -> Result<Vec<u8>, PdfError> {
        let mut o = RenderOptions::with_dpi(SCAN_DPI).as_jpeg(SCAN_JPEG_QUALITY);
        o.max_output_pixels = SCAN_MAX_PIXELS;
        guarded(&format!("image of page {}", index + 1), || {
            render_page(&self.doc, index, &o)
                .map(|r| r.data)
                .map_err(|e| e.to_string())
        })
    }
}

/// `text` of a span with every point between two runs of digits that `pdf_oxide` put
/// for a column gap turned back into a space: a point whose width (`widths`, one per
/// character) is at least 0.4 of the font size, and in a monospaced font also wider than
/// the digits of the span.
pub fn unmerge_digits(text: &str, widths: &[f32], font_size: f32, monospace: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    if widths.len() != chars.len() || font_size <= 0.0 || !chars.contains(&'.') {
        return text.to_string();
    }
    let digit = chars
        .iter()
        .zip(widths)
        .filter(|(c, _)| c.is_ascii_digit())
        .map(|(_, w)| *w)
        .fold(0.0f32, f32::max);
    chars
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let between = i > 0
                && i + 1 < chars.len()
                && chars[i - 1].is_ascii_digit()
                && chars[i + 1].is_ascii_digit();
            let wide = widths[i] >= 0.4 * font_size && (!monospace || widths[i] > 1.2 * digit);
            if c == '.' && between && wide {
                ' '
            } else {
                c
            }
        })
        .collect()
}

fn thai(c: char) -> bool {
    ('\u{0e00}'..='\u{0e7f}').contains(&c)
}

/// A line as quotes are compared: single spaces, none next to a Thai letter (Thai has no
/// spaces between words, and a span may break inside a word), no private-use symbols
/// (the bullets of table rows), and the angle quotes the guard of the model puts for
/// angle brackets (`sikkatu_llm::guard::without_brackets`) back as brackets, so a value
/// the model copies from its block (`›50.0`) is the one the report prints (`>50.0`).
pub fn norm(s: &str) -> String {
    let kept: String = s
        .chars()
        .map(|c| match c {
            '\u{e000}'..='\u{f8ff}' => ' ',
            '\u{2039}' => '<',
            '\u{203a}' => '>',
            _ => c,
        })
        .collect();
    let mut out = String::new();
    for w in kept.split_whitespace() {
        let glue = out.chars().last().is_some_and(thai) || w.chars().next().is_some_and(thai);
        if !out.is_empty() && !glue {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// Whether `quote` stands within one line of `lines`, both as [`norm`] writes them. An
/// empty quote is not found.
pub fn found(lines: &[String], quote: &str) -> bool {
    let q = norm(quote);
    !q.is_empty() && lines.iter().any(|l| norm(l).contains(&q))
}

/// A text as two writings of it are compared when they differ in signs and not in what they say
/// (PR 6.9): small letters, no spaces and no lines between the columns of a table, one dash, one
/// quotation mark for inches however they are put, no signs above or below Thai letters (a reader
/// and a model put them in another order), and the vowel that has such a sign in it without it.
pub fn loose(s: &str) -> String {
    let mut out = String::new();
    for c in norm(s).chars().flat_map(char::to_lowercase) {
        let c = match c {
            _ if c.is_whitespace() => continue,
            '\u{0e31}' | '\u{0e34}'..='\u{0e3a}' | '\u{0e47}'..='\u{0e4e}' => continue,
            '\u{0e33}' => '\u{0e32}',
            '\u{200b}'..='\u{200d}' | '\u{feff}' => continue,
            '|' | '\u{2502}' => continue,
            '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
            '\u{201c}'..='\u{201f}' | '\u{2033}' => '"',
            '\u{2018}'..='\u{201b}' | '\u{2032}' | '\u{b4}' | '`' => '\'',
            '\u{d7}' => 'x',
            '\u{b2}' => '2',
            '\u{b3}' => '3',
            '\u{b7}' => '.',
            c => c,
        };
        // Two strokes are the sign of inches.
        if c == '\'' && out.ends_with('\'') {
            out.pop();
            out.push('"');
        } else {
            out.push(c);
        }
    }
    out
}

/// The numbers a text prints, in their order: digits with the marks between them, every mark a
/// point.
pub fn numbers_in(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut now = String::new();
    for c in s.chars().chain([' ']) {
        match c {
            '0'..='9' => now.push(c),
            '.' | ',' if !now.is_empty() && !now.ends_with('.') => now.push('.'),
            _ => {
                let n = now.trim_end_matches('.');
                if !n.is_empty() {
                    out.push(n.to_string());
                }
                now.clear();
            }
        }
    }
    out
}

/// The numbers of `s` that say how much something is: not those beyond which it is, the `>50.0`
/// of what an instrument could not measure (PR 6.9).
pub fn measured_in(s: &str) -> Vec<String> {
    let beyond = ['<', '>', '\u{2264}', '\u{2265}'];
    let mut parts = s.split(beyond);
    let first = parts.next().unwrap_or_default();
    let rest = parts.map(|p| {
        let p = p.trim_start_matches(['=', ' ']);
        p.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ',')
    });
    [first]
        .into_iter()
        .chain(rest)
        .flat_map(numbers_in)
        .collect()
}

/// So many numbers of a quote tell its line by themselves.
const NUMBERS_MIN: usize = 3;
/// So many lines in a row may be one row of a table to a model.
const LINES_MAX: usize = 3;

/// The printed text `quote` stands in (PR 6.9): the line it is a part of, word for word or as
/// [`loose`] writes both; else the one line, or the few in a row, that have its numbers in its
/// order: a model leaves out an empty cell, or joins what the page prints in two lines. None
/// when it stands nowhere, or could stand in several places.
pub fn line_of(lines: &[String], quote: &str) -> Option<String> {
    let exact = norm(quote);
    if exact.is_empty() {
        return None;
    }
    if let Some(l) = lines.iter().find(|l| norm(l).contains(&exact)) {
        return Some(l.clone());
    }
    let q = loose(quote);
    if let Some(l) = lines.iter().find(|l| loose(l).contains(&q)) {
        return Some(l.clone());
    }
    let wanted = numbers_in(quote);
    if wanted.len() < NUMBERS_MIN {
        return None;
    }
    let holds = |text: &str| {
        let mut left = wanted.iter();
        let mut next = left.next();
        for n in numbers_in(text) {
            if next == Some(&n) {
                next = left.next();
            }
        }
        next.is_none()
    };
    (1..=LINES_MAX).find_map(|n| {
        let mut places = lines.windows(n).map(|w| w.join(" ")).filter(|t| holds(t));
        let place = places.next()?;
        places.next().is_none().then_some(place)
    })
}

/// Whether `text` (a paragraph, which runs over lines) stands in `lines` read as one
/// text, both as [`norm`] writes them.
pub fn found_across(lines: &[String], text: &str) -> bool {
    let q = norm(text);
    !q.is_empty() && norm(&lines.join(" ")).contains(&q)
}

/// The same, both as [`loose`] writes them (PR 6.9).
pub fn found_across_loosely(lines: &[String], text: &str) -> bool {
    let q = loose(text);
    !q.is_empty() && loose(&lines.join(" ")).contains(&q)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/geology/pdf")
    }

    fn pdf(name: &str) -> Pdf {
        let bytes = std::fs::read(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        open(&bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }

    /// A span of `text` at `x0`, its middle at `yc`, in print of the size `size`: every sign of
    /// half of that.
    fn span(text: &str, x0: f32, yc: f32, size: f32) -> Span {
        let n = text.chars().count();
        Span {
            yc,
            x0,
            x1: x0 + n as f32 * size / 2.0,
            h: size,
            size,
            text: text.to_string(),
            widths: vec![size / 2.0; n],
            turned: Turned::No,
        }
    }

    fn texts(all: &[Span]) -> Vec<&str> {
        all.iter().map(|s| &s.text[..]).collect()
    }

    #[test]
    fn raised_signs_are_told_from_the_figures_beside_them() {
        // The number of a note after a value, on its line and over it.
        for up in [0.0, 3.0] {
            let all = raised(vec![
                span("64", 100.0, 50.0, 10.0),
                span("3", 110.0, 50.0 + up, 6.0),
            ]);
            assert_eq!(texts(&all), ["64\u{b3}"]);
        }
        // A unit whose figure stands over a blank left for it.
        let all = raised(vec![
            span("m /h", 100.0, 50.0, 10.0),
            span("3", 105.0, 53.0, 6.0),
        ]);
        assert_eq!(texts(&all), ["m\u{b3}/h"]);
        // The degrees stand before what they are of.
        let all = raised(vec![
            span("o", 96.8, 53.0, 6.0),
            span("C(DB)", 100.0, 50.0, 10.0),
        ]);
        assert_eq!(texts(&all), ["\u{b0}C(DB)"]);
        // A figure of the same print, one further away and a word are what they were.
        for (text, x0, size) in [("3", 110.0, 10.0), ("3", 125.0, 6.0), ("kW", 110.0, 6.0)] {
            let all = raised(vec![
                span("64", 100.0, 50.0, 10.0),
                span(text, x0, 50.0, size),
            ]);
            assert_eq!(texts(&all), ["64", text]);
        }
    }

    #[test]
    fn figures_a_narrow_column_has_broken_off_go_back_to_their_numbers() {
        // `57.98`, `57.76` and `57.55` one under the other: the last figure of each has fallen a
        // row down, that of the last one onto nothing.
        let row = |yc: f32, whole: &str, from_above: &str| {
            let own = (!whole.is_empty()).then(|| span(whole, 100.0, yc, 10.0));
            let fallen = (!from_above.is_empty()).then(|| span(from_above, 107.0, yc, 10.0));
            own.into_iter().chain(fallen)
        };
        let table = |last: &str| -> Vec<Span> {
            let rows = [
                (50.0, "57.9", ""),
                (38.0, "57.7", "8"),
                (26.0, "57.5", "6"),
                (14.0, "", last),
            ];
            rows.into_iter()
                .flat_map(|(y, a, b)| row(y, a, b))
                .collect()
        };
        assert_eq!(texts(&wrapped(table("5"))), ["57.98", "57.76", "57.55"]);
        // A figure by itself elsewhere is a number of its own.
        let mut all = table("");
        all.push(span("7", 300.0, 14.0, 10.0));
        assert_eq!(texts(&wrapped(all)), ["57.98", "57.76", "57.5", "7"]);
    }

    #[test]
    fn a_limit_is_no_measured_number() {
        let line = "1.50 - 1.95 CL 42.4 >50.0 50/6\"";
        assert_eq!(measured_in(line), ["1.50", "1.95", "42.4", "50", "6"]);
        assert_eq!(numbers_in(line).len(), 6);
        assert_eq!(measured_in("N \u{2265} 50, w < =9,5% 17"), ["17"]);
        assert_eq!(measured_in(""), [""; 0]);
    }

    #[test]
    fn quotes_are_compared_as_the_spike_compares_them() {
        // Thai: no spaces next to Thai letters; private-use bullets go.
        let water = "\u{e23}\u{e30}\u{e14}\u{e31}\u{e1a} \u{e19}\u{e49}\u{e33}";
        assert_eq!(
            norm(water),
            "\u{e23}\u{e30}\u{e14}\u{e31}\u{e1a}\u{e19}\u{e49}\u{e33}"
        );
        assert_eq!(norm("\u{f0b7} 1.00  -  1.45 CL"), "1.00 - 1.45 CL");
        // The guard's angle quotes are brackets again.
        assert!(found(
            &["2.00 - 2.45 CL >50.0".to_string()],
            "CL \u{203a}50.0"
        ));
        assert!(!found(&["a b".to_string()], " "));
        let lines = vec!["It is recommended".to_string(), "to use piles.".to_string()];
        assert!(found_across(&lines, "recommended to use piles."));
        assert!(!found(&lines, "recommended to use piles."));
    }

    /// What models do to a row when they copy it: it is found all the same, but never where
    /// it could be another one.
    #[test]
    fn a_line_is_known_by_a_careless_quote() {
        let lines: Vec<String> = [
            "BH \u{2013} 1 Depth (m.)",
            "1.50 - 1.95 CL 42.4 20.8 21.6 21.0 2.04 >50.0 50/6''",
            "2.00 - 2.45 CL - - - 18.0 2.18 - 67",
            "2.50 - 2.95 CL 38.9 22.5",
            "16.4 17.6 2.16 >50.0 50",
            "3.00 1.0 2.0 3.0",
            "3.00 1.0 2.0 3.0 total",
            "\u{e23}\u{e30}\u{e14}\u{e31}\u{e1a}\u{e19}\u{e49}\u{e4d}\u{e32} 1.20",
        ]
        .map(String::from)
        .into();
        let at = |q: &str| {
            let found = line_of(&lines, q)?;
            Some(
                lines
                    .iter()
                    .position(|l| found.starts_with(l.as_str()))
                    .unwrap(),
            )
        };
        assert_eq!(at("CL 42.4 20.8"), Some(1));
        assert_eq!(
            at("1.50\u{2013}1.95 cl 42.4 20.8 21.6 21.0 2.04 >50.0 50/6\""),
            Some(1)
        );
        assert_eq!(at("BH-1 depth"), Some(0));
        assert_eq!(at("BH-1 | Depth"), Some(0));
        assert_eq!(at("2.00 - 2.45 | CL | 18.0 | 2.18 | 67"), Some(2));
        // Two printed lines the model took for one row.
        assert_eq!(at("2.50 - 2.95 CL 38.9 22.5 16.4 17.6 2.16"), Some(3));
        // The signs of Thai in another order, and the vowel written as one letter.
        assert_eq!(
            at("\u{e23}\u{e30}\u{e14}\u{e31}\u{e1a}\u{e19}\u{e49}\u{e33}"),
            Some(7)
        );
        // Its numbers stand in two places, stand nowhere, or are too few to tell.
        assert_eq!(at("3.00 | 1.0 | 2.0 | 3.0 |"), Some(5));
        assert_eq!(at("3.00 m, 1.0, 2.0, 3.0"), None);
        assert_eq!(at("1.50 - 1.95 CL 44.4 20.8 21.6"), None);
        assert_eq!(at("N 18.0"), None);
        assert_eq!(at(" "), None);
        assert_eq!(
            numbers_in("12,5 (0.22 x 0.22) 50/6'' 7."),
            ["12.5", "0.22", "0.22", "50", "6", "7"]
        );
    }

    /// The liquid and the plastic limit of a row, joined by `pdf_oxide` into 34.17, are
    /// two numbers again; a printed point stays (the widths of DejaVu Sans at 12 pt, as
    /// `pdf_oxide` gives them for `tests/geology/pdf/en.pdf`).
    #[test]
    fn digits_joined_across_a_column_part_again() {
        let d = 7.634_766_6;
        assert_eq!(
            unmerge_digits("34.17", &[d, d, 12.773_437, d, d], 12.0, false),
            "34 17"
        );
        assert_eq!(
            unmerge_digits("18.2", &[d, d, 3.814_453_6, d], 12.0, false),
            "18.2"
        );
        // Monospaced: a point as wide as a digit is printed.
        assert_eq!(unmerge_digits("1.5", &[7.2, 7.2, 7.2], 12.0, true), "1.5");
        assert_eq!(unmerge_digits("1.5", &[7.2, 12.0, 7.2], 12.0, true), "1 5");
        // Without the widths of every letter nothing is guessed.
        assert_eq!(unmerge_digits("34.17", &[d], 12.0, false), "34.17");
        assert_eq!(unmerge_digits("a.b", &[d, 12.0, d], 12.0, false), "a.b");
    }

    #[test]
    fn rows_of_the_test_reports_stay_whole_and_a_scan_is_drawn() {
        // Every row of a table of the test reports is one line of its page.
        let text = std::fs::read_to_string(dir().join("rows.json")).unwrap();
        let rows: serde_json::Value = serde_json::from_str(&text).unwrap();
        let mut seen = 0;
        for (name, list) in rows.as_object().unwrap() {
            let p = pdf(name);
            for r in list.as_array().unwrap() {
                let page = r["page"].as_u64().unwrap() as usize - 1;
                let q = r["quote"].as_str().unwrap();
                let lines = p.lines(page).unwrap();
                assert!(
                    found(&lines, q),
                    "{name} page {}: {q}\n{lines:#?}",
                    page + 1
                );
                seen += 1;
            }
        }
        assert!(seen >= 40, "{seen}");
        // Laid out, a line has the same words, and the cells of a column stand together: the
        // three cells the refusal of B-1 has none for leave their place.
        for name in ["en.pdf", "ru.pdf", "zh.pdf", "th.pdf", "cpt.pdf"] {
            for p in pdf(name).pages().unwrap() {
                let words = |l: &String| norm(l);
                assert!(
                    p.lines.iter().map(words).eq(p.laid.iter().map(words)),
                    "{name}"
                );
            }
        }
        let laid = pdf("th.pdf").page(0).unwrap().laid;
        let all = laid.join("\n");
        assert!(laid.iter().any(|l| l.contains("   ")), "{all}");
        // The scan has no text and is drawn as a JPEG.
        let scan = pdf("scan.pdf");
        let pages = scan.pages().unwrap();
        assert!(pages.iter().all(Page::scan), "{pages:?}");
        let jpeg = scan.image(0).unwrap();
        assert_eq!(&jpeg[..3], [0xff, 0xd8, 0xff]);
        assert!(jpeg.len() > 20_000, "{}", jpeg.len());
        assert!(!pdf("en.pdf").pages().unwrap()[0].scan());
        // What is not a PDF is refused, not a crash.
        assert!(open(b"not a pdf").is_err());
    }

    /// A page with a picture of one grey dot, `/I`, and what `drawn` does with it and with text.
    fn sheet(drawn: &str) -> Page {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Contents 6 0 R /Resources << \
             /Font << /F 4 0 R >> /XObject << /I 5 0 R >> >> >>"
                .to_string(),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
            "<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray \
             /BitsPerComponent 8 /Length 1 >>\nstream\n8\nendstream"
                .to_string(),
            format!("<< /Length {} >>\nstream\n{drawn}\nendstream", drawn.len()),
        ];
        let mut out = "%PDF-1.4\n".to_string();
        let mut places = String::new();
        for (i, object) in objects.iter().enumerate() {
            places.push_str(&format!("{:010} 00000 n \n", out.len()));
            out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", i + 1));
        }
        let at = out.len();
        out.push_str(&format!(
            "xref\n0 7\n0000000000 65535 f \n{places}trailer\n<< /Size 7 /Root 1 0 R >>\n\
             startxref\n{at}\n%%EOF\n"
        ));
        open(out.as_bytes()).unwrap().page(0).unwrap()
    }

    /// A scan with its text recognized is known for one, however the text was hidden, and so is a
    /// page that a picture takes; one with a letterhead under its words is neither.
    #[test]
    fn a_text_nobody_sees_is_of_a_scan() {
        let text = "BT /F 11 Tf 60 700 Td (1.50 9 18.2) Tj ET";
        let whole = "q 600 0 0 800 0 0 cm /I Do Q";
        let unseen = text.replace("BT", "BT 3 Tr");
        for (drawn, picture, recognized) in [
            (format!("{whole} {unseen}"), true, true),
            (format!("{text} {whole}"), true, true),
            (format!("{whole} {text}"), true, false),
            (
                format!("{text} q 500 0 0 400 50 100 cm /I Do Q"),
                true,
                false,
            ),
            (
                format!("{text} q 200 0 0 100 50 750 cm /I Do Q"),
                false,
                false,
            ),
            (text.to_string(), false, false),
        ] {
            let page = sheet(&drawn);
            assert_eq!(page.lines, ["1.50 9 18.2"], "{drawn}");
            assert_eq!(
                (page.picture, page.recognized),
                (picture, recognized),
                "{drawn}"
            );
        }
        assert!(sheet(whole).scan());
    }

    /// A file locked with a password is told from a broken one; one that only forbids to print or
    /// to copy opens for everybody.
    #[test]
    fn a_locked_file_is_told() {
        let bytes = |name: &str| std::fs::read(dir().join(name)).unwrap();
        let e = open(&bytes("locked.pdf")).err().unwrap();
        assert_eq!(e.0, LOCKED);
        let page = pdf("limited.pdf").page(0).unwrap();
        assert_eq!(page.lines, ["Boring B-1, elevation 102.5 ft"]);
        assert_ne!(open(b"%PDF-1.4 and no more").err().unwrap().0, LOCKED);
    }

    #[test]
    fn digits_and_letters_of_other_scripts_are_read_as_ours() {
        // Thai, Arabic and wide digits; wide letters and signs among Chinese ones.
        let of = "\u{e51}\u{e52}.\u{e55} \u{661}\u{662}\u{66b}\u{665} \u{ff11}\u{ff12}\u{ff0e}\u{ff15}\u{ff4d}";
        assert_eq!(plain(of), "12.5 12.5 12.5m");
        assert_eq!(plain("BH-1 \u{9ecf}\u{571f}"), "BH-1 \u{9ecf}\u{571f}");
    }
}
