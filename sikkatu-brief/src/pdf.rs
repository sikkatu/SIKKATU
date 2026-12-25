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

use std::panic::{catch_unwind, AssertUnwindSafe};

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
}

impl Page {
    /// A page without any text: a scan, or a drawing.
    pub fn scan(&self) -> bool {
        self.lines.is_empty()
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
    Ok(Pdf { doc, pages })
}

/// One span: the middle of its box (y up), its left and right edges, its height, its text.
struct Span {
    yc: f32,
    x0: f32,
    x1: f32,
    h: f32,
    text: String,
}

impl Span {
    /// Whether a space parts it from what ends at `x1`.
    fn apart(&self, x1: f32) -> bool {
        self.x0 - x1 > 0.15 * self.h.max(1.0)
    }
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
}

/// The widest gap kept in a laid line, letters.
const GAP_MAX: usize = 60;

impl Grid {
    fn of(rows: &[Vec<Span>]) -> Grid {
        let all = || rows.iter().flatten();
        let mut letters: Vec<f32> = all()
            .filter(|s| width(&s.text) > 1)
            .map(|s| (s.x1 - s.x0) / width(&s.text) as f32)
            .filter(|w| *w > 0.0)
            .collect();
        letters.sort_by(f32::total_cmp);
        let middle = letters.get(letters.len() / 2).copied();
        Grid {
            left: all().map(|s| s.x0).fold(f32::INFINITY, f32::min),
            letter: middle.unwrap_or(5.0).max(1.0),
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
        let spans = guarded(&format!("page {}", index + 1), || {
            self.doc.extract_spans(index).map_err(|e| e.to_string())
        })?;
        let mut v: Vec<Span> = spans
            .iter()
            .map(|s| Span {
                yc: s.bbox.y + s.bbox.height / 2.0,
                x0: s.bbox.x,
                x1: s.bbox.x + s.bbox.width,
                h: s.bbox.height,
                text: unmerge_digits(&s.text, &s.char_widths, s.font_size, s.is_monospace),
            })
            .collect();
        v.sort_by(|a, b| b.yc.total_cmp(&a.yc).then(a.x0.total_cmp(&b.x0)));
        let mut rows: Vec<Vec<Span>> = Vec::new();
        for s in v {
            match rows.last_mut() {
                Some(r) if (r[0].yc - s.yc).abs() < 0.5 * r[0].h.max(s.h).max(1.0) => r.push(s),
                _ => rows.push(vec![s]),
            }
        }
        for r in &mut rows {
            r.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        }
        let grid = Grid::of(&rows);
        let both = rows.iter().map(|r| {
            let mut out = String::new();
            let mut last: Option<f32> = None;
            for s in r {
                if last.is_some_and(|x1| s.apart(x1)) && !out.ends_with(' ') {
                    out.push(' ');
                }
                out.push_str(&s.text);
                last = Some(s.x1);
            }
            let line = out.split_whitespace().collect::<Vec<_>>().join(" ");
            (line, grid.lay(r))
        });
        let (lines, laid) = both.filter(|(l, _)| !l.is_empty()).unzip();
        Ok(Page {
            number: index as u32 + 1,
            lines,
            laid,
        })
    }

    /// Every page with its lines.
    pub fn pages(&self) -> Result<Vec<Page>, PdfError> {
        (0..self.pages).map(|i| self.page(i)).collect()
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
}
