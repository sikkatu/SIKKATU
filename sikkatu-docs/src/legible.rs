// SPDX-License-Identifier: AGPL-3.0-or-later
//! Whether a sheet can be read by one who builds from it. Its DXF is taken the way any CAD takes
//! it, group by group, with nothing of what the sheet was drawn by: two texts at one place, a
//! text that goes over a line of a table, a text or a line beyond the frame or on the title block
//! are named, and so are a text that the line under another one goes through, a dimension that says
//! another length than there is between its two points, and one that ends at nothing drawn.
//!
//! `cargo xtask chain` asks it about every drawing of a release, and the tests about the sheets
//! of roofs of any shape.

use std::collections::BTreeMap;

use serde::Serialize;
use sikkatu_model::{sha256_hex, Sha256Hex};

use crate::form::Stand;
use crate::paper::{wide, P2};

/// So much of the edge of a text may stand on another one, or beyond the frame, millimetres of
/// paper: letters are not as wide as the widest of them.
const LEAST_MM: f64 = 0.25;

/// An entity of a DXF: its kind and its groups.
pub(crate) struct Entity<'a> {
    pub(crate) kind: &'a str,
    pub(crate) groups: Vec<(i32, &'a str)>,
    /// Whether it is of the picture of a dimension.
    picture: bool,
}

impl<'a> Entity<'a> {
    pub(crate) fn text(&self, code: i32) -> Option<&'a str> {
        self.groups.iter().find(|g| g.0 == code).map(|g| g.1)
    }

    pub(crate) fn number(&self, code: i32) -> f64 {
        self.all(code).next().unwrap_or(0.0)
    }

    fn all(&self, code: i32) -> impl Iterator<Item = f64> + '_ {
        let own = self.groups.iter().filter(move |g| g.0 == code);
        own.filter_map(|g| g.1.trim().parse().ok())
    }

    pub(crate) fn layer(&self) -> &'a str {
        self.text(8).unwrap_or_default()
    }

    /// Its points, where it is made of straight lines, or its corners.
    pub(crate) fn points(&self) -> Vec<P2> {
        match self.kind {
            "LINE" => vec![
                [self.number(10), self.number(20)],
                [self.number(11), self.number(21)],
            ],
            "LWPOLYLINE" => self
                .all(10)
                .zip(self.all(20))
                .map(|(x, y)| [x, y])
                .collect(),
            "CIRCLE" => {
                let ([x, y], r) = ([self.number(10), self.number(20)], self.number(40));
                vec![[x - r, y - r], [x + r, y + r]]
            }
            "TEXT" => self.room().to_vec(),
            _ => Vec::new(),
        }
    }

    /// The point a text stands by: one that is not set out from its left end has a second one.
    pub(crate) fn stands(&self) -> P2 {
        let first = self.kind != "TEXT" || self.number(72) == 0.0 && self.number(73) == 0.0;
        let by = if first { 10 } else { 11 };
        [self.number(by), self.number(by + 10)]
    }

    /// The corners of the room a line of text takes.
    fn room(&self) -> [P2; 4] {
        let high = self.number(40);
        let long = wide(self.text(1).unwrap_or_default()) * high;
        let (along, up) = (self.number(72) as i64, self.number(73) as i64);
        let at = self.stands();
        let x = match along {
            1 | 4 => -long / 2.0,
            2 => -long,
            _ => 0.0,
        };
        let y = match up {
            2 => -high / 2.0,
            3 => -high,
            _ => 0.0,
        };
        let turn = self.number(50).to_radians();
        let (sin, cos) = (libm::sin(turn), libm::cos(turn));
        let on = |u: f64, v: f64| [at[0] + cos * u - sin * v, at[1] + sin * u + cos * v];
        [
            on(x, y),
            on(x + long, y),
            on(x + long, y + high),
            on(x, y + high),
        ]
    }
}

/// What a DXF shows: the entities of the model, and those of the pictures of its dimensions.
pub(crate) fn shown(text: &str) -> Vec<Entity<'_>> {
    let mut lines = text.lines();
    let mut out: Vec<Entity> = Vec::new();
    // Where one is in the file, and whether in the picture of a dimension.
    let (mut section, mut picture) = ("", false);
    let mut last: Option<Entity> = None;
    while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
        let Ok(code) = code.trim().parse::<i32>() else {
            continue;
        };
        let value = value.trim_end();
        if code != 0 {
            if let Some(e) = &mut last {
                e.groups.push((code, value));
            }
            continue;
        }
        // The one before it is over; that at the end of the file is only its mark.
        if let Some(e) = last.take() {
            match e.kind {
                "SECTION" => section = e.text(2).unwrap_or_default(),
                "BLOCK" => picture = e.text(2).is_some_and(|name| name.starts_with("*D")),
                "ENDBLK" => picture = false,
                "ENDSEC" => {}
                _ if section == "ENTITIES" => out.push(e),
                _ if section == "BLOCKS" && picture => out.push(Entity { picture, ..e }),
                _ => {}
            }
        }
        last = Some(Entity {
            kind: value,
            groups: Vec::new(),
            picture: false,
        });
    }
    out
}

/// The text of a paragraph, its rows parted by `\P`: a long one is in pieces, the last of them by
/// another number.
pub(crate) fn paragraph(e: &Entity) -> String {
    let pieces = e.groups.iter().filter(|g| g.0 == 3 || g.0 == 1);
    pieces.map(|g| g.1).collect()
}

/// What a drawing holds (PR 6.4), for the list of a release: whoever reads the file back finds the
/// same or has another drawing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Census {
    /// How many entities of each kind there are on each layer.
    pub layers: BTreeMap<String, BTreeMap<String, u64>>,
    /// The hash of all its strings, the numbers of its dimensions among them: in the order of their
    /// letters, a line for each.
    pub texts: Sha256Hex,
}

impl Census {
    /// Of entities by their layers and kinds, and of strings.
    pub(crate) fn of<'a>(
        all: impl Iterator<Item = (&'a str, &'a str)>,
        mut texts: Vec<String>,
    ) -> Census {
        let mut layers: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
        for (layer, kind) in all {
            let own = layers.entry(layer.to_string()).or_default();
            *own.entry(kind.to_string()).or_default() += 1;
        }
        texts.sort_unstable();
        let lines: String = texts.iter().flat_map(|t| [t.as_str(), "\n"]).collect();
        Census {
            layers,
            texts: sha256_hex(lines.as_bytes()),
        }
    }

    /// What of it is otherwise in `found`: `DIM DIMENSION 57 / 56`.
    pub(crate) fn unlike(&self, found: &Census) -> Vec<String> {
        let counts = |c: &Census| -> BTreeMap<String, u64> {
            let of = |(layer, own): (&String, &BTreeMap<String, u64>)| -> Vec<(String, u64)> {
                own.iter()
                    .map(|(kind, n)| (format!("{layer} {kind}"), *n))
                    .collect()
            };
            c.layers.iter().flat_map(of).collect()
        };
        let (own, there) = (counts(self), counts(found));
        let of = |all: &BTreeMap<String, u64>, k: &str| all.get(k).copied().unwrap_or(0);
        let mut keys: Vec<&String> = own.keys().chain(there.keys()).collect();
        keys.sort();
        keys.dedup();
        let unlike = keys.into_iter().filter(|k| of(&own, k) != of(&there, k));
        let mut out: Vec<String> = unlike
            .map(|k| format!("{k} {} / {}", of(&own, k), of(&there, k)))
            .collect();
        if self.texts != found.texts {
            out.push("texts".to_string());
        }
        out
    }
}

/// What the file of a drawing holds.
pub fn census(dxf: &[u8]) -> Census {
    let text = String::from_utf8_lossy(dxf);
    let all = shown(&text);
    let texts = all.iter().filter_map(|e| match e.kind {
        "TEXT" => Some(e.text(1).unwrap_or_default().to_string()),
        "MTEXT" => Some(paragraph(e)),
        _ => None,
    });
    let own = all
        .iter()
        .filter(|e| !e.picture)
        .map(|e| (e.layer(), e.kind));
    Census::of(own, texts.collect())
}

/// The texts of a sheet, the numbers of its dimensions among them.
pub fn texts(dxf: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(dxf);
    let all = shown(&text).into_iter().filter(|e| e.kind == "TEXT");
    all.filter_map(|e| Some(e.text(1)?.to_string())).collect()
}

/// The corners of a box about points.
pub(crate) fn about(points: &[P2]) -> [P2; 2] {
    points
        .iter()
        .fold([[f64::MAX; 2], [f64::MIN; 2]], |[lo, hi], p| {
            [
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            ]
        })
}

/// Whether two boxes that may stand at any angle have more than `least` in common along each of
/// their sides.
fn meet(a: &[P2; 4], b: &[P2; 4], least: f64) -> bool {
    let apart = |of: &[P2; 4], k: usize| {
        let side = [of[k + 1][0] - of[k][0], of[k + 1][1] - of[k][1]];
        let long = (side[0] * side[0] + side[1] * side[1]).sqrt();
        if long < 1e-9 {
            return false;
        }
        let along = |p: &P2| (p[0] * side[0] + p[1] * side[1]) / long;
        let span = |of: &[P2; 4]| {
            let on = of.iter().map(along);
            on.fold([f64::MAX, f64::MIN], |[lo, hi], v| [lo.min(v), hi.max(v)])
        };
        let ([a0, a1], [b0, b1]) = (span(a), span(b));
        a1.min(b1) - a0.max(b0) <= least
    };
    ![(a, 0), (a, 1), (b, 0), (b, 1)]
        .into_iter()
        .any(|(of, k)| apart(of, k))
}

/// Level lines of the layer of texts that are longer have words over them.
const SHELF_MM: f64 = 8.0;

/// Whether a line goes through the room of a text, more than `least` from each of its sides.
fn through(line: [P2; 2], room: &[P2; 4], least: f64) -> bool {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for k in [1, 3] {
        let side = [room[k][0] - room[0][0], room[k][1] - room[0][1]];
        let long = (side[0] * side[0] + side[1] * side[1]).sqrt();
        let on = |p: P2| along([p[0] - room[0][0], p[1] - room[0][1]], side) / long;
        let [a, b] = line.map(on);
        let ends = [least, long - least];
        if (b - a).abs() < 1e-9 {
            if a <= ends[0] || a >= ends[1] {
                return false;
            }
            continue;
        }
        let [s, t] = ends.map(|v| (v - a) / (b - a));
        from = from.max(s.min(t));
        to = to.min(s.max(t));
    }
    from < to
}

/// So far from what is drawn a dimension may end, and so much another length it may say than it
/// measures, millimetres: a sheet has whole ones.
const END_MM: f64 = 1.0;

fn along(p: P2, way: P2) -> f64 {
    p[0] * way[0] + p[1] * way[1]
}

/// Where two lines cross, each no longer than it is.
fn crossing([a, b]: [P2; 2], [c, d]: [P2; 2]) -> Option<P2> {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = u[0] * v[1] - u[1] * v[0];
    if den.abs() < 1e-9 {
        return None;
    }
    let w = [c[0] - a[0], c[1] - a[1]];
    let t = (w[0] * v[1] - w[1] * v[0]) / den;
    let s = (w[0] * u[1] - w[1] * u[0]) / den;
    let on = |k: f64| (-1e-3..=1.001).contains(&k);
    (on(t) && on(s)).then(|| [a[0] + u[0] * t, a[1] + u[1] * t])
}

/// The dimensions that measure something else than they say, or end at nothing: at no corner, no
/// middle of a line, no centre, and nowhere an axis crosses a line.
fn untrue(all: &[Entity]) -> Vec<String> {
    let drawn = |e: &&Entity| !matches!(e.layer(), "FRAME" | "TITLE" | "PAPER" | "TEXT" | "DIM");
    let mut marks: Vec<P2> = Vec::new();
    let mut lines: Vec<([P2; 2], bool)> = Vec::new();
    for e in all.iter().filter(drawn) {
        let points = e.points();
        let mid = |a: P2, b: P2| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        match e.kind {
            "LINE" | "LWPOLYLINE" => {
                marks.extend(&points);
                let closed = e.kind == "LWPOLYLINE" && e.number(70) as i64 & 1 == 1;
                let last = points.last().zip(points.first()).filter(|_| closed);
                let sides = points.windows(2).map(|w| [w[0], w[1]]);
                for [a, b] in sides.chain(last.map(|(a, b)| [*a, *b])) {
                    marks.push(mid(a, b));
                    lines.push(([a, b], e.layer() == "AXIS"));
                }
            }
            "CIRCLE" => {
                marks.extend(&points);
                marks.push(mid(points[0], points[1]));
            }
            _ => {}
        }
    }
    let axes = || lines.iter().filter(|l| l.1);
    let mut out = Vec::new();
    for e in all.iter().filter(|e| e.kind == "DIMENSION") {
        let [a, b] = [13, 14].map(|c| [e.number(c), e.number(c + 10)]);
        let (sin, cos) = match e.text(50) {
            Some(_) => libm::sincos(e.number(50).to_radians()),
            None => {
                let d = [b[0] - a[0], b[1] - a[1]];
                let long = along(d, d).sqrt().max(1e-9);
                (d[1] / long, d[0] / long)
            }
        };
        let way = [cos, sin];
        let [from, to] = [a, b].map(|p| along(p, way));
        let said = e.number(42);
        if ((to - from).abs() - said).abs() > END_MM {
            out.push(format!("{said} measures {:.0}", (to - from).abs()));
        }
        for end in [from, to] {
            let near = |p: &P2| (along(*p, way) - end).abs() <= END_MM;
            let crosses = |x: &([P2; 2], bool)| {
                let mut all = axes().filter_map(|a| crossing(a.0, x.0));
                all.any(|p| near(&p))
            };
            if !marks.iter().any(near) && !lines.iter().any(crosses) {
                out.push(format!("{said:.0} ends at nothing"));
                break;
            }
        }
    }
    out
}

/// The words and the numbers something drawn goes through: a wall, an axis, the line of another
/// size. One can still read them, so a sheet of a crowded roof may have a few; a plan has none.
pub fn struck(dxf: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(dxf);
    let all = shown(&text);
    let Some(stand) = Stand::of(&all) else {
        return Vec::new();
    };
    let least = LEAST_MM * stand.scale;
    let drawn = all
        .iter()
        .filter(|e| !matches!(e.layer(), "FRAME" | "TITLE" | "PAPER"));
    let mut lines: Vec<(&str, [P2; 2])> = Vec::new();
    for e in drawn.filter(|e| matches!(e.kind, "LINE" | "LWPOLYLINE")) {
        let points = e.points();
        let closed = e.kind == "LWPOLYLINE" && e.number(70) as i64 & 1 == 1;
        let last = points.last().zip(points.first()).filter(|_| closed);
        let sides = points.windows(2).map(|w| [w[0], w[1]]);
        lines.extend(
            sides
                .chain(last.map(|(a, b)| [*a, *b]))
                .map(|l| (e.layer(), l)),
        );
    }
    let mut out = Vec::new();
    for e in all.iter().filter(|e| e.kind == "TEXT") {
        let room = e.room();
        let mut on: Vec<&str> = lines
            .iter()
            .filter(|l| through(l.1, &room, least))
            .map(|l| l.0)
            .collect();
        on.sort_unstable();
        on.dedup();
        if !on.is_empty() {
            let [x, y] = room[0].map(|v| v.round());
            let text = e.text(1).unwrap_or_default();
            out.push(format!(
                "\"{text}\" at {x}, {y} is struck by {}",
                on.join(", ")
            ));
        }
    }
    out
}

/// What keeps a sheet from being read; empty for one that is in order. A file that is no sheet
/// of ours, without a frame, says so.
pub fn faults(dxf: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(dxf);
    let all = shown(&text);
    let Some(stand) = Stand::of(&all) else {
        return vec!["there is no frame".to_string()];
    };
    let (frame, title, k) = (stand.frame, stand.title, stand.scale);
    let least = LEAST_MM * k;
    let mut out = Vec::new();
    for e in &all {
        if matches!(e.layer(), "FRAME" | "TITLE" | "PAPER") {
            continue;
        }
        let points = e.points();
        if points.is_empty() {
            continue;
        }
        let name = match e.kind {
            "TEXT" => format!("\"{}\"", e.text(1).unwrap_or_default()),
            kind => format!("{kind} on {}", e.layer()),
        };
        let [lo, hi] = about(&points);
        let beyond = (0..2).any(|c| lo[c] < frame[0][c] - least || hi[c] > frame[1][c] + least);
        let on = (0..2).all(|c| lo[c] < title[1][c] - least && hi[c] > title[0][c] + least);
        if beyond {
            out.push(format!("{name} is beyond the frame"));
        } else if on {
            out.push(format!("{name} is on the title block"));
        }
    }
    let texts: Vec<(&Entity, [P2; 4])> = all
        .iter()
        .filter(|e| e.kind == "TEXT")
        .map(|e| (e, e.room()))
        .collect();
    for (i, (a, one)) in texts.iter().enumerate() {
        for (b, other) in &texts[i + 1..] {
            if meet(one, other, 2.0 * least) {
                let [a, b] = [a, b].map(|e| e.text(1).unwrap_or_default());
                out.push(format!("\"{a}\" stands on \"{b}\""));
            }
        }
    }
    for e in all.iter().filter(|e| e.kind == "LINE") {
        let [a, b] = e.points()[..] else { continue };
        if e.layer() != "TEXT" || (a[1] - b[1]).abs() > least || (a[0] - b[0]).abs() < SHELF_MM * k
        {
            continue;
        }
        let own = texts
            .iter()
            .filter(|(_, room)| through([a, b], room, least));
        out.extend(own.map(|(e, _)| {
            let text = e.text(1).unwrap_or_default();
            format!("\"{text}\" has the line under another text through it")
        }));
    }
    let of_tables = |e: &&Entity| e.kind == "LINE" && matches!(e.layer(), "TITLE" | "FRAME");
    let of_tables: Vec<[P2; 2]> = all
        .iter()
        .filter(of_tables)
        .map(|e| about(&e.points()))
        .collect();
    for (e, room) in &texts {
        let [lo, hi] = about(room);
        let over = |[a, b]: &[P2; 2]| (0..2).all(|c| lo[c] + least < b[c] && a[c] < hi[c] - least);
        if of_tables.iter().any(over) {
            let text = e.text(1).unwrap_or_default();
            out.push(format!("\"{text}\" goes over a line of a table"));
        }
    }
    out.extend(untrue(&all));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paper::{Paper, Stand, Title};

    fn sheet(draw: impl Fn(&mut Paper)) -> Vec<String> {
        let mut p = Paper::new(10.0).unwrap();
        draw(&mut p);
        let title = Title {
            house: "a house".into(),
            name: "a sheet".into(),
            number: "R-01".into(),
            scale: "1:10".into(),
            date: "01.01.2026".into(),
            units: "mm".into(),
        };
        p.frame([0.0; 2], "A3", &title);
        faults(&p.bytes().unwrap())
    }

    #[test]
    fn two_texts_need_two_places() {
        let at = |a: P2, b: P2, way: P2| {
            sheet(|p| {
                p.text("first", a, 2.5, Stand::Left, "TEXT");
                p.text_along("second", b, 2.5, way, Stand::Left);
            })
        };
        let level = [1.0, 0.0];
        assert!(at([1000.0, 1000.0], [1000.0, 1040.0], level).is_empty());
        let one = ["\"first\" stands on \"second\""];
        assert_eq!(at([1000.0, 1000.0], [1050.0, 1010.0], level), one);
        // At an angle: beside it their boxes meet, they do not.
        let slant = [0.8, 0.6];
        assert_eq!(at([1000.0, 1000.0], [1020.0, 990.0], slant), one);
        assert!(at([1000.0, 1000.0], [980.0, 1020.0], slant).is_empty());
        // By its right end, or by its middle.
        let ends = |a: Stand, b: Stand| {
            sheet(|p| {
                p.text("first", [1000.0, 1000.0], 2.5, a, "TEXT");
                p.text("second", [1010.0, 1000.0], 2.5, b, "TEXT");
            })
        };
        assert!(ends(Stand::Right, Stand::Left).is_empty());
        assert_eq!(ends(Stand::Middle, Stand::Left), one);
        assert_eq!(ends(Stand::Right, Stand::Middle), one);
        // The number of a dimension is a text as well.
        let row = sheet(|p| {
            p.line(
                [1000.0, 1000.0],
                [2000.0, 1000.0],
                "TIMBER",
                crate::paper::Ink::Seen,
            );
            p.dim([1000.0, 1000.0], [2000.0, 1000.0], level, [0.0, 900.0]);
            p.text("text", [1480.0, 910.0], 2.5, Stand::Left, "TEXT");
        });
        assert_eq!(row.len(), 1, "{row:?}");
        assert!(row[0].contains("\"1000\""), "{row:?}");
    }

    /// The line under a text keeps off the others; that to what it is of may go anywhere.
    #[test]
    fn a_shelf_goes_through_no_text() {
        let ink = crate::paper::Ink::Thin;
        let at = |a: P2, b: P2| {
            sheet(|p| {
                p.text("word", [1000.0, 1000.0], 2.5, Stand::Left, "TEXT");
                p.line(a, b, "TEXT", ink);
            })
        };
        assert!(at([1000.0, 992.0], [1200.0, 992.0]).is_empty());
        let one = ["\"word\" has the line under another text through it"];
        assert_eq!(at([1000.0, 1010.0], [1200.0, 1010.0]), one);
        assert!(at([1000.0, 960.0], [1040.0, 1060.0]).is_empty());
        // A short one is the arrow of a mark.
        assert!(at([1000.0, 1010.0], [1050.0, 1010.0]).is_empty());
    }

    /// A dimension goes from something drawn to something drawn: from a corner, from the middle
    /// of an end, from where an axis crosses an edge; and it says what it measures.
    #[test]
    fn a_dimension_ends_at_something() {
        let ink = crate::paper::Ink::Seen;
        let on = |a: P2, b: P2, way: P2| {
            sheet(|p| {
                let ring = [[1000.0, 1000.0], [2000.0, 1000.0], [2000.0, 1200.0]];
                p.path(&ring, true, "TIMBER", ink);
                p.line([900.0, 1100.0], [2100.0, 1100.0], "AXIS", ink);
                p.dim(a, b, way, [1500.0, 700.0]);
            })
        };
        let level = [1.0, 0.0];
        assert!(on([1000.0, 1000.0], [2000.0, 1200.0], level).is_empty());
        // The middle of its lower side.
        assert!(on([1500.0, 1000.0], [2000.0, 1000.0], level).is_empty());
        let off = on([1000.0, 1000.0], [1700.0, 1000.0], level);
        assert_eq!(off, ["700 ends at nothing"]);
        // Along the slanted side its two points are not as far from the line of the dimension.
        let long = 1040000f64.sqrt();
        let way = [1000.0 / long, 200.0 / long];
        assert!(on([1000.0, 1000.0], [2000.0, 1200.0], way).is_empty());
        assert!(on([1000.0, 1000.0], [2000.0, 1000.0], way).is_empty());
        // Where the axis crosses the slanted side: there is no corner there.
        let across = [way[1], -way[0]];
        assert!(on([1500.0, 1100.0], [2000.0, 1000.0], across).is_empty());
        let text = "0\nSECTION\n2\nENTITIES\n0\nDIMENSION\n42\n35\n13\n0\n23\n0\n14\n100\n24\n0\n";
        let all = format!("{text}0\nLINE\n8\nTIMBER\n10\n0\n20\n0\n11\n100\n21\n0\n0\nEOF\n");
        assert_eq!(untrue(&shown(&all)), ["35 measures 100"]);
    }

    /// A cell 20 mm wide: "a word" is 11.7 mm wide with letters of 2.5 mm, and a Russian one of
    /// six letters 14.1, for so wide are they in SikkatuCAD (PR 5.4).
    #[test]
    fn a_text_keeps_to_its_cell() {
        let ink = crate::paper::Ink::Seen;
        let cell = |text: &str, from: f64| {
            sheet(|p| {
                for x in [1000.0, 1200.0] {
                    p.line([x, 1000.0], [x, 1050.0], "TITLE", ink);
                }
                for y in [1000.0, 1050.0] {
                    p.line([1000.0, y], [1200.0, y], "TITLE", ink);
                }
                p.text(text, [1000.0 + from, 1010.0], 2.5, Stand::Left, "TEXT");
            })
        };
        assert!(cell("a word", 80.0).is_empty());
        let over = |t: &str| vec![format!("\"{t}\" goes over a line of a table")];
        assert_eq!(cell("a word", 95.0), over("a word"));
        let wide = "\u{448}\u{438}\u{440}\u{438}\u{43d}\u{430}";
        assert!(cell(wide, 55.0).is_empty());
        assert_eq!(cell(wide, 65.0), over(wide));
    }

    #[test]
    fn a_sheet_keeps_to_its_frame() {
        let out = sheet(|p| {
            p.line(
                [100.0, 1000.0],
                [2000.0, 1000.0],
                "AXIS",
                crate::paper::Ink::Thin,
            )
        });
        assert_eq!(out, ["LINE on AXIS is beyond the frame"]);
        let on = sheet(|p| p.text("text", [3500.0, 200.0], 2.5, Stand::Left, "TEXT"));
        assert_eq!(on, ["\"text\" is on the title block"]);
        assert_eq!(faults(b"0\nEOF\n"), ["there is no frame"]);
    }
}
