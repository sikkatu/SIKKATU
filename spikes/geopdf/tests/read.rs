// SPDX-License-Identifier: AGPL-3.0-or-later
//! PR 3.8 acceptance: every row of the test tables (English SPT log and laboratory
//! summary, Russian table of soil elements and a borehole column, Chinese table of soil
//! layers and pile parameters, Thai water levels, a CPT table) comes out of its PDF as
//! one line with its cells in order, on its page; a scanned page has no text and is drawn
//! as an image; with GEOPDF_TH01 set to the PDF of th-geo-01 (the owner's copy, not in the
//! repository) every row of tests/geology/th01 is found on its page.
use pdf_oxide::PdfDocument;
use s_geopdf_probe::{found, is_scan, norm, page_lines, render_png, th01_quotes};
use std::path::{Path, PathBuf};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("samples")
}

fn open(name: &str) -> PdfDocument {
    PdfDocument::open(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn rows_of_every_sample_stay_whole() {
    let text = std::fs::read_to_string(dir().join("quotes.json")).unwrap();
    let quotes: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut seen = 0;
    for (name, rows) in quotes.as_object().unwrap() {
        let doc = open(name);
        for r in rows.as_array().unwrap() {
            let page = r["page"].as_u64().unwrap() as usize - 1;
            let q = r["quote"].as_str().unwrap();
            let lines = page_lines(&doc, page);
            assert!(
                found(&lines, q),
                "{name} page {}: {q}\n{lines:#?}",
                page + 1
            );
            seen += 1;
        }
    }
    assert_eq!(seen, 27);
}

#[test]
fn chinese_and_thai_letters_come_out_right() {
    // Chromium writes these fonts as Type 3: the letters, not only the digits, must be
    // right, or a model would read garbage around the numbers.
    let zh = page_lines(&open("zh.pdf"), 0).join("\n");
    assert!(
        zh.contains("\u{5f3a}\u{98ce}\u{5316}\u{6ce5}\u{5ca9}"),
        "{zh}"
    );
    let th = page_lines(&open("th.pdf"), 0).join("\n");
    let water = "\u{e23}\u{e30}\u{e14}\u{e31}\u{e1a}\u{e19}\u{e49}\u{e33}";
    assert!(norm(&th).contains(water), "{th}");
}

#[test]
fn a_scan_has_no_text_and_is_drawn() {
    let doc = open("scan.pdf");
    assert!(is_scan(&doc, 0));
    let png = render_png(&doc, 0, 100);
    assert_eq!(&png[1..4], b"PNG");
    assert!(png.len() > 10_000, "{}", png.len());
    assert!(!is_scan(&open("en.pdf"), 0));
}

#[test]
fn the_thai_report_reads_whole_when_the_owner_gives_it() {
    let Ok(path) = std::env::var("GEOPDF_TH01") else {
        eprintln!("GEOPDF_TH01 is not set: the report of th-geo-01 is not in the repository");
        return;
    };
    let doc = PdfDocument::open(&path).expect("the PDF of th-geo-01");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let quotes = th01_quotes(&repo);
    assert_eq!(quotes.len(), 166);
    let missed: Vec<&(u32, String)> = quotes
        .iter()
        .filter(|(p, q)| !found(&page_lines(&doc, *p as usize - 1), q))
        .collect();
    assert!(missed.is_empty(), "{missed:#?}");
}
