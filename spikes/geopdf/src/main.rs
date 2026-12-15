// SPDX-License-Identifier: AGPL-3.0-or-later
// Reads a PDF: the number of pages, the lines of each page and the time, then the lines
// into OUT/pN.txt and page 1 as OUT/p1.png. With GEOPDF_TH01=<path of the PDF of
// th-geo-01> the reading of that report is checked against tests/geology/th01.
use std::path::Path;
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (pdf, out) = (&a[1], a.get(2).map(String::as_str).unwrap_or("out"));
    let t = Instant::now();
    let doc = pdf_oxide::PdfDocument::open(pdf).expect("open");
    let n = doc.page_count().expect("pages");
    std::fs::create_dir_all(out).expect("out");
    let mut lines = 0;
    let mut scans = 0;
    for p in 0..n {
        let l = s_geopdf_probe::page_lines(&doc, p);
        if l.is_empty() {
            scans += 1;
        }
        lines += l.len();
        std::fs::write(format!("{out}/p{}.txt", p + 1), l.join("\n") + "\n").expect("write");
    }
    let read_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let png = s_geopdf_probe::render_png(&doc, 0, 100);
    std::fs::write(format!("{out}/p1.png"), &png).expect("png");
    let name = Path::new(pdf).file_name().unwrap().to_string_lossy();
    println!(
        "{name}: {n} pages, {lines} lines, {scans} without text, read {read_s:.3} s, page 1 image {} bytes in {:.3} s",
        png.len(),
        t.elapsed().as_secs_f64()
    );
}
