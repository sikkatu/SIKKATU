// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sheets on paper (PR 6.9), to print them, or to send them to whoever builds. The core of
//! SikkatuCAD makes a PDF of each of them (`sikkatu_verify::cad::print`), in letters as wide as
//! [`crate::paper::wide`] has them; here several of them become one file.

use pdf_oxide::editor::DocumentEditor;

/// The pages of `all`, one after another, as one document that is called `title`.
pub fn joined(all: &[Vec<u8>], title: &str) -> Result<Vec<u8>, String> {
    let said = |e: pdf_oxide::Error| format!("PDF: {e}");
    let (first, more) = all.split_first().ok_or("PDF: there are no pages")?;
    let mut out = DocumentEditor::from_bytes(first.clone()).map_err(said)?;
    for one in more {
        out.merge_from_bytes(one).map_err(said)?;
    }
    out.set_title(title);
    out.set_producer("Sikkatu");
    out.save_to_bytes().map_err(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_become_one() {
        let one = |text: &str| {
            let mut pdf = pdf_oxide::api::Pdf::from_text(text).unwrap();
            pdf.save_to_bytes().unwrap()
        };
        let title = "\u{414}\u{43e}\u{43c}";
        let all = joined(&[one("first"), one("second")], title).unwrap();
        let doc = pdf_oxide::PdfDocument::from_bytes(all.clone()).unwrap();
        assert_eq!(doc.page_count().unwrap(), 2);
        for (i, text) in ["first", "second"].iter().enumerate() {
            assert!(doc.extract_text(i).unwrap().contains(text));
        }
        let mut read = DocumentEditor::from_bytes(all).unwrap();
        assert_eq!(read.title().unwrap().as_deref(), Some(title));
        assert!(joined(&[], title).is_err());
    }
}
