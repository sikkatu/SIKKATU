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
//! (a row of the report) is checked against ([`found`]).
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

impl Pdf {
    /// The number of pages.
    pub fn page_count(&self) -> usize {
        self.pages
    }

    /// The lines of page `index` (from 0), top to bottom; none for a page without text.
    pub fn lines(&self, index: usize) -> Result<Vec<String>, PdfError> {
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
        Ok(rows
            .into_iter()
            .map(|mut r| {
                r.sort_by(|a, b| a.x0.total_cmp(&b.x0));
                let mut out = String::new();
                let mut last: Option<f32> = None;
                for s in &r {
                    if let Some(x1) = last {
                        if s.x0 - x1 > 0.15 * s.h.max(1.0) && !out.ends_with(' ') {
                            out.push(' ');
                        }
                    }
                    out.push_str(&s.text);
                    last = Some(s.x1);
                }
                out.split_whitespace().collect::<Vec<_>>().join(" ")
            })
            .filter(|l| !l.is_empty())
            .collect())
    }

    /// Every page with its lines.
    pub fn pages(&self) -> Result<Vec<Page>, PdfError> {
        (0..self.pages)
            .map(|i| {
                Ok(Page {
                    number: i as u32 + 1,
                    lines: self.lines(i)?,
                })
            })
            .collect()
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

/// Whether `text` (a paragraph, which runs over lines) stands in `lines` read as one
/// text, both as [`norm`] writes them.
pub fn found_across(lines: &[String], text: &str) -> bool {
    let q = norm(text);
    !q.is_empty() && norm(&lines.join(" ")).contains(&q)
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
