// SPDX-License-Identifier: AGPL-3.0-or-later
//! The paper of a sheet (PR 6.4): its edge, its frame and its title block, form 3 of
//! GOST R 21.101-2026. The papers, the lines of the forms, their cells and their words in five
//! languages stand in `data/gost-r-21.101-2026.json`; SikkatuCAD reads the same file, so the
//! sheets of both programs are one set.
//!
//! A cell says only what the house says: nobody signs for a person, and the number of sheets in a
//! set is told by who puts the set together.
//!
//! A finished drawing is read by its frame alone ([`Stand`]): it is one closed line on its layer and
//! has the sides of the frame of a known paper at some scale. So nothing has to be told beside the
//! file, and a sheet stays one after another program has changed it.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use sikkatu_model::lang::{current, Lang};

use crate::legible::{about, Entity};
use crate::paper::{lines, wide, P2};

/// The form of the title block of a sheet of drawings.
const DRAWINGS: &str = "3";

#[derive(Deserialize)]
struct File {
    papers: BTreeMap<String, P2>,
    frame: Edges,
    pick: BTreeMap<String, Vec<(String, Vec<f64>)>>,
    lines: Widths,
    forms: BTreeMap<String, Form>,
    side: Form,
}

#[derive(Deserialize)]
struct Edges {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

#[derive(Deserialize)]
struct Widths {
    thick: f64,
    thin: f64,
}

/// A table of lines, words and cells; its points are from the lower left corner of it.
#[derive(Deserialize)]
struct Form {
    #[serde(default)]
    size: P2,
    #[serde(default)]
    thick: Vec<[f64; 4]>,
    #[serde(default)]
    thin: Vec<[f64; 4]>,
    words: Vec<Said>,
    cells: Vec<Cell>,
}

/// A word that is printed in a form.
#[derive(Deserialize)]
struct Said {
    #[serde(rename = "box")]
    room: [f64; 4],
    cap: f64,
    #[serde(default)]
    align: String,
    #[serde(flatten)]
    words: BTreeMap<String, serde_json::Value>,
}

/// A cell that is filled in, by its number in the standard.
#[derive(Deserialize)]
struct Cell {
    graph: String,
    #[serde(rename = "box")]
    room: [f64; 4],
    caps: Vec<f64>,
    #[serde(default)]
    align: String,
    #[serde(default)]
    before: BTreeMap<String, String>,
}

fn file() -> &'static File {
    static F: OnceLock<File> = OnceLock::new();
    F.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/gost-r-21.101-2026.json"))
            .expect("data/gost-r-21.101-2026.json holds the forms of the sheets")
    })
}

fn block() -> &'static Form {
    &file().forms[DRAWINGS]
}

/// The language of the file by ours.
fn tongue() -> &'static str {
    match current() {
        Lang::Ru => "ru",
        Lang::En => "en",
        Lang::ZhCn => "zh",
        Lang::Th => "th",
        Lang::EsMx => "es",
    }
}

/// The papers by their names, wide and high, millimetres.
pub fn papers() -> &'static BTreeMap<String, P2> {
    &file().papers
}

/// From the edge of the paper to the frame: on the left, below, on the right and above.
pub fn margins() -> [f64; 4] {
    let e = &file().frame;
    [e.left, e.bottom, e.right, e.top]
}

/// The title block, wide and high.
pub fn size() -> P2 {
    block().size
}

/// The papers and the scales a kind of view is tried on, the first that has room for it: those of
/// the standard, or our own for a plot.
pub fn tries(kind: &str) -> Vec<(&'static str, f64)> {
    let own = (kind == "plot").then_some(&crate::paper::sheets().plot);
    let all = own.or_else(|| file().pick.get(kind)).into_iter().flatten();
    all.flat_map(|(paper, scales)| scales.iter().map(|k| (paper.as_str(), *k)))
        .collect()
}

/// A line of the paper with its width in hundredths of a millimetre.
pub(crate) type Drawn = ([P2; 2], i16);

/// A row of words: where it begins or, `upright`, where it does and goes up from there; how high its
/// capitals are.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub text: String,
    pub at: P2,
    pub high: f64,
    pub upright: bool,
}

/// The lines and the words of the title block and of the table beside the frame, millimetres of the
/// paper from its lower left corner. `graphs`: what is known of the sheet, by the numbers of the
/// cells.
pub(crate) fn drawn(paper: P2, graphs: &[(&str, String)]) -> (Vec<Drawn>, Vec<Row>) {
    let [left, below, right, _] = margins();
    let (f, title) = (file(), block());
    let (mut all, mut rows) = (Vec::new(), Vec::new());
    let corner = [paper[0] - right - title.size[0], below];
    for (form, at, upright) in [(title, corner, false), (&f.side, [left, below], true)] {
        for (own, width) in [(&form.thin, f.lines.thin), (&form.thick, f.lines.thick)] {
            let width = (width * 100.0).round() as i16;
            let on = |x: f64, y: f64| [at[0] + x, at[1] + y];
            all.extend(
                own.iter()
                    .map(|[a, b, c, d]| ([on(*a, *b), on(*c, *d)], width)),
            );
        }
        let placed = |[a, b, c, d]: [f64; 4]| [at[0] + a, at[1] + b, at[0] + c, at[1] + d];
        for w in &form.words {
            let text = w.words.get(tongue()).and_then(|t| t.as_str());
            let caps = [w.cap, 2.2, 2.0, 1.8];
            let own = set(
                text.unwrap_or_default(),
                placed(w.room),
                &caps,
                &w.align,
                upright,
            );
            rows.extend(own);
        }
        for c in &form.cells {
            let Some((_, text)) = graphs.iter().find(|(graph, _)| *graph == c.graph) else {
                continue;
            };
            let text = match c.before.get(tongue()) {
                Some(word) if !text.is_empty() => format!("{word} {text}"),
                _ => text.clone(),
            };
            rows.extend(set(&text, placed(c.room), &c.caps, &c.align, upright));
        }
    }
    (all, rows)
}

/// From one row of a cell to the next, by the height of its capitals.
const ROW: f64 = 1.6;

/// Words in a cell: in rows, as high as the first of the heights at which they go in, and lower where
/// they do not even at the last.
fn set(text: &str, [x0, y0, x1, y1]: [f64; 4], caps: &[f64], align: &str, up: bool) -> Vec<Row> {
    let (long, high) = if up {
        (y1 - y0, x1 - x0)
    } else {
        (x1 - x0, y1 - y0)
    };
    // A narrow cell has little air to give.
    let air = match long {
        l if l > 45.0 => 2.0,
        l if l > 15.0 => 1.0,
        _ => 0.4,
    };
    let (room, least) = (long - 2.0 * air, caps.last().copied().unwrap_or(1.8));
    let lower = (1..12).map(|n| least * (1.0 - 0.05 * f64::from(n)));
    let tall = |cap: f64, n: usize| cap + ROW * cap * n.saturating_sub(1) as f64;
    // Chinese breaks anywhere, a word of another language, or one of a few signs, only where nothing
    // else is left.
    let parted = |rows: &[String]| {
        let words = text.split_whitespace().count();
        let long = text.chars().count() > 4 && text.chars().any(|c| c as u32 >= 0x2e80);
        rows.len() > words && !long
    };
    let fits = |cap: f64| {
        let rows = lines(text, room / cap);
        let widest = rows.iter().map(|r| wide(r)).fold(0.0, f64::max) * cap;
        let fits = widest <= room && tall(cap, rows.len()) <= high - 0.6 && !parted(&rows);
        fits.then_some((cap, rows))
    };
    let own = caps.iter().copied().chain(lower).find_map(fits);
    let (cap, rows) = own.unwrap_or_else(|| (least * 0.4, lines(text, room / (least * 0.4))));
    let from = (high - tall(cap, rows.len())) / 2.0 + cap;
    let one = |(i, text): (usize, String)| {
        let down = from + ROW * cap * i as f64;
        let along = match align {
            "left" => air.max(1.0),
            _ => (long - wide(&text) * cap) / 2.0,
        };
        let at = if up {
            [x0 + down, y0 + along]
        } else {
            [x0 + along, y1 - down]
        };
        Row {
            text,
            at,
            high: cap,
            upright: up,
        }
    };
    rows.into_iter().enumerate().map(one).collect()
}

/// Where the paper of a sheet is in its drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stand {
    pub format: &'static str,
    /// The two corners of the paper, of its frame and of its title block.
    pub edge: [P2; 2],
    pub frame: [P2; 2],
    pub title: [P2; 2],
    /// Millimetres of the house in one of the paper.
    pub scale: f64,
}

/// How much another shape than a paper has a frame may have.
const LIKE: f64 = 0.004;

impl Stand {
    /// By the largest closed line on the layer of the frame that is the frame of a known paper; none
    /// for a drawing without one.
    pub fn of(all: &[Entity]) -> Option<Stand> {
        let closed = |e: &&Entity| {
            let line = e.kind == "LWPOLYLINE" && e.layer().eq_ignore_ascii_case("FRAME");
            line && e.number(70) as i64 & 1 == 1 && e.points().len() == 4
        };
        let rings = all.iter().filter(closed).map(|e| about(&e.points()));
        let own = rings.flat_map(|ring| papers().iter().filter_map(move |p| Stand::on(ring, p)));
        own.max_by(|a, b| a.wide().total_cmp(&b.wide()))
    }

    fn on(frame: [P2; 2], (format, size): (&'static String, &P2)) -> Option<Stand> {
        let [left, below, right, above] = margins();
        let own = [size[0] - left - right, size[1] - below - above];
        let is = [0, 1].map(|c| frame[1][c] - frame[0][c]);
        // The corners of the frame are rounded: a scale has no more digits than this.
        let scale = (is[0] / own[0] * 1e4).round() / 1e4;
        if scale <= 0.0 || (is[1] / (own[1] * scale) - 1.0).abs() > LIKE {
            return None;
        }
        let (lo, [w, h]) = (frame[0], block().size);
        let edge = [lo[0] - left * scale, lo[1] - below * scale];
        Some(Stand {
            format,
            edge: [edge, [edge[0] + size[0] * scale, edge[1] + size[1] * scale]],
            frame,
            title: [
                [frame[1][0] - w * scale, lo[1]],
                [frame[1][0], lo[1] + h * scale],
            ],
            scale,
        })
    }

    fn wide(&self) -> f64 {
        self.edge[1][0] - self.edge[0][0]
    }

    /// What a cell of the title block says: its rows from the upper one.
    pub fn said<'a>(&self, all: &[Entity<'a>], graph: &str) -> Vec<&'a str> {
        let cell = block().cells.iter().find(|c| c.graph == graph);
        cell.map_or(Vec::new(), |c| self.within(all, c.room))
    }

    /// The words of the title block that begin in a box, from its lower left corner in millimetres of
    /// paper.
    pub fn within<'a>(&self, all: &[Entity<'a>], room: [f64; 4]) -> Vec<&'a str> {
        let mut rows: Vec<(f64, &str)> = Vec::new();
        for e in all
            .iter()
            .filter(|e| e.kind == "TEXT" && e.layer() == "TITLE")
        {
            let at = e.stands();
            let [x, y] = [0, 1].map(|c| (at[c] - self.title[0][c]) / self.scale);
            let [x0, y0, x1, y1] = room;
            if x0 <= x && x <= x1 && y0 <= y && y <= y1 {
                rows.push((y, e.text(1).unwrap_or_default()));
            }
        }
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        rows.into_iter().map(|r| r.1).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::lang::with;

    /// Form 3 is 185 by 55 mm, and every word that is printed in it stands in its cell in each
    /// language, no letter lower than 1.8 mm.
    #[test]
    fn the_words_of_the_form_stand_in_their_cells() {
        assert_eq!(size(), [185.0, 55.0]);
        assert_eq!(margins(), [20.0, 5.0, 5.0, 5.0]);
        for lang in Lang::ALL {
            with(lang, || {
                let (all, rows) = drawn(papers()["A3"], &[]);
                assert!(all.len() > 30 && rows.len() > 12, "{}", lang.tag());
                for r in &rows {
                    assert!(r.high >= 1.8 && !r.text.is_empty(), "{r:?}");
                }
            });
        }
    }

    /// A name of a house takes rows, and lower letters where it is long.
    #[test]
    fn a_long_name_takes_rows() {
        let room = [0.0, 0.0, 70.0, 15.0];
        let caps = [3.5, 2.5, 1.8];
        let of = |t: &str| set(t, room, &caps, "", false);
        let one = of("Plan");
        assert_eq!((one.len(), one[0].high), (1, 3.5));
        // In the middle of its cell.
        assert!((one[0].at[1] + 1.75 - 7.5).abs() < 1e-9);
        let two = of("The plan of the storey under the roof");
        assert_eq!((two.len(), two[0].high), (2, 3.5));
        assert!(two[0].at[1] > two[1].at[1]);
        let long = of(&"a word and one more ".repeat(12));
        assert!(long[0].high < 1.8 && long[0].high > 0.8, "{long:?}");
        // A word of a few signs of Chinese is lower and whole.
        let stage = set(
            "\u{65bd}\u{5de5}\u{56fe}",
            [0.0, 0.0, 15.0, 10.0],
            &caps,
            "",
            false,
        );
        assert_eq!((stage.len(), stage[0].high), (1, 2.5));
        // Read from below, its rows go to the right.
        let up = set(
            "One and two and three",
            [0.0, 0.0, 9.0, 30.0],
            &caps,
            "",
            true,
        );
        assert!(up.len() == 2 && up[0].at[0] < up[1].at[0] && up[0].upright);
    }

    /// The papers of the plans, the first that is tried is an A3 at 1:50.
    #[test]
    fn a_plan_is_tried_on_small_paper_first() {
        let all = tries("plan");
        assert_eq!(all[..3], [("A3", 50.0), ("A3", 75.0), ("A3", 100.0)]);
        assert!(all.contains(&("A2", 100.0)) && tries("no such view").is_empty());
    }
}
