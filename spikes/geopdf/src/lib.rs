// SPDX-License-Identifier: AGPL-3.0-or-later
//! S-GEOPDF probe (PR 3.8): the pages of a site investigation report in PDF as lines of
//! text and as images, with `pdf_oxide` 0.3.78 (pure Rust, MIT OR Apache-2.0).
//!
//! `pdf_oxide` gives text three ways. Its page text (`extract_text`) loses tables whose
//! cells it reads as separate blocks (the pressure tables of the Thai sample); its
//! characters (`extract_chars`) come out wrong for Type 3 fonts (Chinese and Thai as
//! Chromium writes them). Its spans (`extract_spans`, a run of text with its box) are
//! right everywhere, so the lines are built here from spans: spans whose middles lie
//! within half a line height of each other form a line, left to right, a space where
//! the gap is wider than 0.15 of the height. A table row then stays one line with its
//! cells in order, which is what a quote of a value (a row of the report) is checked
//! against.

use pdf_oxide::PdfDocument;

/// One span: the middle of its box (y up), its left and right edges, its height, its text.
struct Span {
    yc: f32,
    x0: f32,
    x1: f32,
    h: f32,
    text: String,
}

/// The lines of a page, top to bottom.
pub fn page_lines(doc: &PdfDocument, page: usize) -> Vec<String> {
    let spans = doc.extract_spans(page).unwrap_or_default();
    let mut v: Vec<Span> = spans
        .iter()
        .map(|s| Span {
            yc: s.bbox.y + s.bbox.height / 2.0,
            x0: s.bbox.x,
            x1: s.bbox.x + s.bbox.width,
            h: s.bbox.height,
            text: s.text.clone(),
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
    rows.into_iter()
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
        .collect()
}

fn thai(c: char) -> bool {
    ('\u{0e00}'..='\u{0e7f}').contains(&c)
}

/// A line as quotes are compared: single spaces, none next to a Thai letter (Thai has no
/// spaces between words, and a span may break inside a word), no private-use symbols
/// (the bullets of table rows).
pub fn norm(s: &str) -> String {
    let kept: String = s
        .chars()
        .map(|c| {
            if ('\u{e000}'..='\u{f8ff}').contains(&c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    let mut out = String::new();
    for w in words {
        let glue = out.chars().last().is_some_and(thai) || w.chars().next().is_some_and(thai);
        if !out.is_empty() && !glue {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// Whether `quote` stands within one line of `lines`, both normalized.
pub fn found(lines: &[String], quote: &str) -> bool {
    let q = norm(quote);
    lines.iter().any(|l| norm(l).contains(&q))
}

/// A page without any text: a scan, for a model that reads images.
pub fn is_scan(doc: &PdfDocument, page: usize) -> bool {
    page_lines(doc, page).is_empty()
}

/// The page as a PNG at `dpi`.
pub fn render_png(doc: &PdfDocument, page: usize, dpi: u32) -> Vec<u8> {
    let mut o = pdf_oxide::rendering::RenderOptions::default();
    o.dpi = dpi;
    pdf_oxide::rendering::render_page(doc, page, &o)
        .expect("render")
        .data
}

/// The quotes of the transfer of `th-geo-01` (`tests/geology/th01/`): every sample row,
/// every pressure row, every row of the pile tables and every tip of their calculation
/// pages, each with its page.
pub fn th01_quotes(repo: &std::path::Path) -> Vec<(u32, String)> {
    use serde_json::Value;
    let read = |p: &str| -> Value {
        serde_json::from_str(&std::fs::read_to_string(repo.join(p)).expect(p)).expect(p)
    };
    let g = read("tests/geology/th01/geology.json");
    let t = read("tests/geology/th01/report-tables.json");
    let mut q = Vec::new();
    let page = |v: &Value| v["page"].as_u64().unwrap() as u32;
    for b in g["boreholes"].as_array().unwrap() {
        for s in b["samples"].as_array().unwrap() {
            q.push((
                page(&s["src"]),
                s["src"]["quote"].as_str().unwrap().to_string(),
            ));
        }
    }
    for s in g["shallow"].as_array().unwrap() {
        q.push((
            page(&s["src"]),
            s["src"]["quote"].as_str().unwrap().to_string(),
        ));
    }
    let f2 = |v: &Value| format!("{:.2}", v.as_f64().unwrap());
    let m2 = |v: &Value| format!("{:.2}", v.as_f64().unwrap() / 1000.0);
    for tb in t["piles"].as_array().unwrap() {
        for r in tb["rows"].as_array().unwrap() {
            let head = match r.get("side_mm") {
                Some(s) => format!("{} x {}", m2(s), m2(s)),
                None => m2(&r["dia_mm"]),
            };
            let qa = &r["qa_t"];
            let row = [
                head,
                m2(&r["tip_mm"]),
                f2(&r["qsf_t"]),
                f2(&r["qeb_t"]),
                f2(&r["wp_t"]),
                f2(&r["qu_t"]),
                f2(&qa["2.5"]),
                f2(&qa["3.0"]),
            ];
            q.push((page(tb), row.join(" ")));
        }
        let pile = g["piles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["borehole"] == tb["borehole"] && p["install"] == tb["install"])
            .unwrap();
        for x in tb["qsf_t_per_m_at_tip"].as_array().unwrap() {
            let qb = pile["qb_t_m2"]
                .as_array()
                .unwrap()
                .iter()
                .find(|y| y["tip_mm"] == x["tip_mm"])
                .unwrap();
            let line = format!("{} {} (Lp) {} Aeb", m2(&x["tip_mm"]), f2(&x["v"]), qb["v"]);
            q.push((tb["calc_page"].as_u64().unwrap() as u32, line));
        }
    }
    q
}
