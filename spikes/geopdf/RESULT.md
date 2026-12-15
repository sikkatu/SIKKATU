# S-GEOPDF: site investigation reports in PDF

Run: `bash spikes/geopdf/run.sh` (first `cargo test --release`, then each test PDF read with its
time into `out/`). `GEOPDF_TH01=<path of the PDF of th-geo-01>` adds the Thai report of PR 3.3;
the PDF is the owner's and is not in the repository, its transfer is `tests/geology/th01/`.
CI job `spike-geopdf` runs the tests.

## The question

Sikkatu takes the user's site investigation report as it comes: a PDF from a laboratory of any
country. Before a language model reads values out of it, Rust has to turn each page into lines
of text in which a row of a table stays one line with its cells in order (a value of the
transfer is checked against its quote, a row of the report), and into an image of the page for
a scan or a drawing. The probe looks for one way to do both on the tablet.

## Test pages

`samples/` holds pages made up for the probe (no real site), printed by Chromium from
`samples/content.json` with `samples/make.js`: an English SPT log and laboratory summary (feet,
blows per 6 inches, refusal `50/4"`, pcf, tsf), a Russian table of soil elements and a borehole
column (decimal commas), a Chinese table of soil layers and pile parameters, Thai water levels,
a CPT table, and `scan.pdf`, page 1 of the English log as an image only. Chromium writes the
Chinese and Thai fonts as Type 3, which is where readers go wrong. `samples/quotes.json` lists
the 27 rows; th-geo-01 adds 166 (36 samples, 16 pressures, 91 pile rows, 23 tips).

## Results (x86_64, 2026-12-15)

| Way | th-geo-01, rows whole | test PDFs, rows whole | Chinese and Thai letters | Code |
| --- | --- | --- | --- | --- |
| `pdf_oxide` 0.3.78, spans with their boxes, lines built here | 166 / 166 | 27 / 27 | right | pure Rust, MIT OR Apache-2.0 |
| `pdf_oxide` 0.3.78, its page text (`extract_text`) | 150 / 166: the pressure tables come out cell by cell | 22 / 27 | right | the same |
| `pdf_oxide` 0.3.78, its characters (`extract_chars`) | 166 / 166 | 22 / 27 | wrong: Type 3 glyphs of Chinese and Thai decode to other letters | the same |
| `pdftotext -layout` (poppler), the reference | 166 / 166 | 27 / 27 | right | C++, GPL, an outside program |

The way taken: `pdf_oxide` spans (`extract_spans`); spans whose middles lie within half a line
height form a line, left to right, with a space where the gap is wider than 0.15 of the height
(`src/lib.rs`). Quotes are compared with single spaces, none next to a Thai letter (Thai has no
spaces between words and a span may break inside a word).

Time: the 74 pages of th-geo-01 are read in 0.17 s; a page image at 100 dpi takes 0.02-0.07 s
(`pdf_oxide` feature `rendering`, tiny-skia). A page without any text (`scan.pdf`) is a scan: it
goes to a model that reads images. The dependencies pass `deny.toml` (licences); there is no C
code to build.

Not built: pdfium (needs a prebuilt `libpdfium.so` for each platform, a C++ engine) and MuPDF (a
C build; reads well, AGPL), since `pdf_oxide` gives both the text and the image of a page in
Rust. OCR without a model (`pdf_oxide` feature `ocr-tract` with PaddleOCR models, or tesseract as
an outside program) is left for later: a scan goes to the model with images.

## On the tablet (to fill from `tablet-report-3.8.md`)

| Item | Result |
| --- | --- |
| Build time of `cargo test --release` | |
| Tests | |
| th-geo-01 (if the owner gives the PDF) | |
| Time of 74 pages; of a page image | |

## Decisions for PR 3.9

1. Pages are read with `pdf_oxide` 0.3.78 (`=0.3.78`, features `rendering`): lines from spans as
   above; a page without text is a scan and goes as an image.
2. A value of the transfer carries its page and a quote; the quote must stand within one line of
   its page, compared as above.
