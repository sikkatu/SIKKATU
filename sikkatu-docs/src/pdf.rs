// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sheets on paper (PR 6.9), to print them, or to send them to whoever builds. The core of
//! SikkatuCAD makes a PDF of each of them (`sikkatu_verify::cad::print`): here is what it is given
//! ([`for_print`]), and how several of them become one file ([`joined`]).

use pdf_oxide::editor::DocumentEditor;

/// So much closer letters stand on paper than the font has them.
const CLOSER: &str = "0.88";

/// The sheet `dxf` for the core of SikkatuCAD. It prints in DejaVu Sans, whose letters are a tenth
/// wider than those of Tahoma that the sheets are made for: in a row of a table, or beside
/// another text, there would be no room for them.
pub fn for_print(dxf: &str) -> String {
    let mut out = String::with_capacity(dxf.len() * 9 / 8);
    let mut lines = dxf.lines();
    let mut is_text = false;
    while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
        out.extend([code, "\n", value, "\n"]);
        match code.trim() {
            "0" => is_text = value.trim() == "TEXT",
            // The width of its letters goes with their height.
            "40" if is_text => out.extend([" 41\n", CLOSER, "\n"]),
            _ => {}
        }
    }
    out
}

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
    use crate::paper::{Paper, Stand};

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

    #[test]
    fn letters_stand_closer_on_paper() {
        let mut p = Paper::new(1.0).unwrap();
        p.text("one", [0.0; 2], 2.5, Stand::Left, "TEXT");
        p.text("two", [0.0, 9.0], 2.5, Stand::Middle, "TEXT");
        let dxf = String::from_utf8(p.bytes().unwrap()).unwrap();
        let print = for_print(&dxf);
        assert_eq!(print.matches("\n 41\n0.88\n").count(), 2);
        let texts = |t: &str| crate::legible::texts(t.as_bytes());
        assert_eq!(texts(&print), texts(&dxf));
        assert_eq!(
            print.replace(" 41\n0.88\n", "").lines().count(),
            dxf.lines().count()
        );
    }
}
