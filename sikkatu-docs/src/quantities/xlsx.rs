// SPDX-License-Identifier: AGPL-3.0-or-later
//! The schedules as one workbook for people (Office Open XML): a sheet each, in the language of
//! the project, with its name and what is in it over the table, numbers that are numbers, the head
//! that stays in sight and is printed on every page.
//!
//! The files in the archive are not packed: packing differs from machine to machine, and a release
//! made twice is the same to the last byte.

use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use super::table::{Cell, Table, Unit};
use super::words::words;

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const DOC: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
/// The lines over a table: its name, what is in it, and its head.
const OVER: usize = 3;
/// How wide a column is at the most, letters; a longer text goes on in the next line.
const WIDE: f64 = 48.0;

/// The styles of cells by their numbers in `styles.xml`.
#[derive(Clone, Copy)]
enum Style {
    Title = 1,
    About,
    Head,
    Text,
    Whole,
    /// Tenths, hundredths, thousandths follow one another.
    Tenths,
    /// The same six in bold, for sums.
    Sum = 9,
}

fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML has no place for the other signs without a shape.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n') => {}
            c => out.push(c),
        }
    }
    out
}

/// The name of a column: `A`, `AB`.
fn letters(k: usize) -> String {
    let mut out = String::new();
    let mut k = k + 1;
    while k > 0 {
        out.insert(0, char::from(b'A' + ((k - 1) % 26) as u8));
        k = (k - 1) / 26;
    }
    out
}

/// How wide a text is, in letters: a Chinese one takes the room of two, the marks over and under
/// Thai letters none.
fn wide(s: &str) -> f64 {
    let one = |c: char| match c as u32 {
        0x0e31 | 0x0e34..=0x0e3a | 0x0e47..=0x0e4e => 0.0,
        0x1100..=0x11ff | 0x2e80..=0xd7af | 0xf900..=0xfaff | 0xff00..=0xff60 => 2.0,
        _ => 1.0,
    };
    s.chars().map(one).sum()
}

/// What a cell shows, and its style.
fn shown(c: &Cell, bold: bool) -> (String, usize) {
    let (text, style) = match c {
        Cell::None => (String::new(), Style::Text as usize),
        Cell::Text(s) => (s.clone(), Style::Text as usize),
        Cell::Word(kind, key) => (words().word(kind, key), Style::Text as usize),
        Cell::Whole(v) => (v.to_string(), Style::Whole as usize),
        Cell::Real(v, u) => {
            let places = Unit::places(*u).clamp(1, 3);
            (u.text(*v), Style::Tenths as usize + places - 1)
        }
    };
    let by = if bold {
        Style::Sum as usize - Style::Text as usize
    } else {
        0
    };
    (text, style + by)
}

fn cell(at: &str, c: &Cell, bold: bool) -> String {
    let (text, style) = shown(c, bold);
    match c {
        _ if text.is_empty() => format!("<c r=\"{at}\" s=\"{style}\"/>"),
        Cell::Whole(_) | Cell::Real(..) => format!("<c r=\"{at}\" s=\"{style}\"><v>{text}</v></c>"),
        _ => words_cell(at, &text, style),
    }
}

fn words_cell(at: &str, text: &str, style: usize) -> String {
    let text = escaped(text);
    format!(
        "<c r=\"{at}\" s=\"{style}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{text}</t></is></c>"
    )
}

fn sheet(t: &Table, first: bool) -> String {
    let heads: Vec<String> = t.columns.iter().map(super::table::Column::head).collect();
    let last = letters(t.columns.len().saturating_sub(1));
    let [name, about] = words().table(t.key);
    let longest = |k: usize| {
        let rows = t
            .rows
            .iter()
            .chain(&t.sums)
            .map(|r| wide(&shown(&r[k], false).0));
        // The head may go on in another line, but its longest word may not.
        let head = heads[k].split(' ').map(wide);
        rows.chain(head).fold(6.0, f64::max).min(WIDE) + 3.0
    };
    let columns: String = (0..t.columns.len())
        .map(|k| {
            let n = k + 1;
            let w = longest(k);
            format!("<col min=\"{n}\" max=\"{n}\" width=\"{w}\" customWidth=\"1\"/>")
        })
        .collect();
    let line = |n: usize, cells: String| format!("<row r=\"{n}\">{cells}</row>");
    let mut rows = line(1, words_cell("A1", name, Style::Title as usize));
    rows += &line(2, words_cell("A2", about, Style::About as usize));
    let head: String = heads
        .iter()
        .enumerate()
        .map(|(k, h)| words_cell(&format!("{}{OVER}", letters(k)), h, Style::Head as usize))
        .collect();
    rows += &line(OVER, head);
    let all = t.rows.iter().map(|r| (r, false));
    let all = all.chain(t.sums.iter().map(|r| (r, true)));
    for (i, (r, bold)) in all.enumerate() {
        let n = OVER + 1 + i;
        let cells = r.iter().enumerate();
        let cells: String = cells
            .map(|(k, c)| cell(&format!("{}{n}", letters(k)), c, bold))
            .collect();
        rows += &line(n, cells);
    }
    let end = OVER + t.rows.len().max(1);
    let next = OVER + 1;
    let chosen = if first { " tabSelected=\"1\"" } else { "" };
    format!(
        "{HEAD}<worksheet xmlns=\"{MAIN}\">\
         <sheetPr><pageSetUpPr fitToPage=\"1\"/></sheetPr>\
         <sheetViews><sheetView workbookViewId=\"0\"{chosen}>\
         <pane ySplit=\"{OVER}\" topLeftCell=\"A{next}\" activePane=\"bottomLeft\" state=\"frozen\"/>\
         </sheetView></sheetViews>\
         <cols>{columns}</cols><sheetData>{rows}</sheetData>\
         <autoFilter ref=\"A{OVER}:{last}{end}\"/>\
         <pageMargins left=\"0.4\" right=\"0.4\" top=\"0.5\" bottom=\"0.5\" header=\"0.3\" footer=\"0.3\"/>\
         <pageSetup paperSize=\"9\" orientation=\"landscape\" fitToWidth=\"1\" fitToHeight=\"0\"/>\
         </worksheet>"
    )
}

fn styles() -> String {
    // Numbers: whole, tenths, hundredths, thousandths.
    let formats = ["0", "0.0", "0.00", "0.000"];
    let numbers: String = formats
        .iter()
        .enumerate()
        .map(|(i, f)| format!("<numFmt numFmtId=\"{}\" formatCode=\"{f}\"/>", 164 + i))
        .collect();
    let font = |bold: bool, size: u32| {
        let b = if bold { "<b/>" } else { "" };
        format!("<font>{b}<sz val=\"{size}\"/><name val=\"Arial\"/></font>")
    };
    let fonts = [font(false, 10), font(true, 14), font(true, 10)].concat();
    let side = |s: &str| format!("<{s} style=\"thin\"><color rgb=\"FFBFBFBF\"/></{s}>");
    let sides = ["left", "right", "top", "bottom"].map(side).concat();
    let one = |number: usize, font: usize, fill: usize, border: usize, align: &str| {
        format!(
            "<xf numFmtId=\"{number}\" fontId=\"{font}\" fillId=\"{fill}\" borderId=\"{border}\" xfId=\"0\" \
             applyNumberFormat=\"1\" applyFont=\"1\" applyFill=\"1\" applyBorder=\"1\" applyAlignment=\"1\">\
             <alignment {align}/></xf>"
        )
    };
    let mut cells = vec![
        "<xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>".to_string(),
        one(0, 1, 0, 0, "vertical=\"center\""),
        one(0, 0, 0, 0, "vertical=\"center\""),
        one(
            0,
            2,
            2,
            1,
            "horizontal=\"center\" vertical=\"center\" wrapText=\"1\"",
        ),
    ];
    for font in [0, 2] {
        cells.push(one(
            0,
            font,
            0,
            1,
            "horizontal=\"left\" vertical=\"top\" wrapText=\"1\" indent=\"1\"",
        ));
        cells.extend((0..formats.len()).map(|i| one(164 + i, font, 0, 1, "vertical=\"top\"")));
    }
    format!(
        "{HEAD}<styleSheet xmlns=\"{MAIN}\"><numFmts count=\"{}\">{numbers}</numFmts>\
         <fonts count=\"3\">{fonts}</fonts>\
         <fills count=\"3\"><fill><patternFill patternType=\"none\"/></fill>\
         <fill><patternFill patternType=\"gray125\"/></fill>\
         <fill><patternFill patternType=\"solid\"><fgColor rgb=\"FFE7ECF1\"/></patternFill></fill></fills>\
         <borders count=\"2\"><border><left/><right/><top/><bottom/><diagonal/></border>\
         <border>{sides}<diagonal/></border></borders>\
         <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
         <cellXfs count=\"{}\">{}</cellXfs>\
         <cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>\
         </styleSheet>",
        formats.len(),
        cells.len(),
        cells.concat(),
    )
}

/// A name a sheet may have: no more than 31 letters, none of those that stand in a reference.
fn sheet_name(s: &str) -> String {
    let fits = |c: &char| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\' | '\'');
    s.chars().filter(fits).take(31).collect()
}

/// The workbook with a sheet for each table.
pub fn workbook(tables: &[Table]) -> std::io::Result<Vec<u8>> {
    let names: Vec<String> = tables
        .iter()
        .map(|t| sheet_name(words().table(t.key)[0]))
        .collect();
    let all = 1..=tables.len();
    let sheets: String = all
        .clone()
        .zip(&names)
        .map(|(n, name)| {
            let name = escaped(name);
            format!("<sheet name=\"{name}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>")
        })
        .collect();
    let titles: String = names
        .iter()
        .enumerate()
        .map(|(k, name)| {
            let name = escaped(name);
            format!(
                "<definedName name=\"_xlnm.Print_Titles\" localSheetId=\"{k}\">\
                 '{name}'!$1:${OVER}</definedName>"
            )
        })
        .collect();
    let book = format!(
        "{HEAD}<workbook xmlns=\"{MAIN}\" xmlns:r=\"{DOC}\">\
         <bookViews><workbookView/></bookViews>\
         <sheets>{sheets}</sheets><definedNames>{titles}</definedNames></workbook>"
    );
    let own = tables.len() + 1;
    let links: String = all
        .clone()
        .map(|n| {
            format!("<Relationship Id=\"rId{n}\" Type=\"{DOC}/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>")
        })
        .collect();
    let links = format!(
        "{HEAD}<Relationships xmlns=\"{PACKAGE}/relationships\">{links}\
         <Relationship Id=\"rId{own}\" Type=\"{DOC}/styles\" Target=\"styles.xml\"/></Relationships>"
    );
    let root = format!(
        "{HEAD}<Relationships xmlns=\"{PACKAGE}/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{DOC}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
    );
    let kind = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let parts: String = all
        .map(|n| {
            format!("<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"{kind}.worksheet+xml\"/>")
        })
        .collect();
    let kinds = format!(
        "{HEAD}<Types xmlns=\"{PACKAGE}/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Override PartName=\"/xl/workbook.xml\" ContentType=\"{kind}.sheet.main+xml\"/>\
         <Override PartName=\"/xl/styles.xml\" ContentType=\"{kind}.styles+xml\"/>{parts}</Types>"
    );
    let mut files = vec![
        ("[Content_Types].xml".to_string(), kinds),
        ("_rels/.rels".to_string(), root),
        ("xl/workbook.xml".to_string(), book),
        ("xl/_rels/workbook.xml.rels".to_string(), links),
        ("xl/styles.xml".to_string(), styles()),
    ];
    for (k, t) in tables.iter().enumerate() {
        let name = format!("xl/worksheets/sheet{}.xml", k + 1);
        files.push((name, sheet(t, k == 0)));
    }
    let as_is = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(DateTime::default());
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        out.start_file(name, as_is)?;
        out.write_all(text.as_bytes())?;
    }
    Ok(out.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_have_letters_as_a_spreadsheet_gives_them() {
        let of = [0, 1, 25, 26, 27, 51, 52, 701, 702].map(letters);
        assert_eq!(of, ["A", "B", "Z", "AA", "AB", "AZ", "BA", "ZZ", "AAA"]);
        assert_eq!(sheet_name("a/b: c'd [e]"), "ab cd e");
        assert_eq!(escaped("a<b & \"c\"\u{1}"), "a&lt;b &amp; &quot;c&quot;");
    }
}
