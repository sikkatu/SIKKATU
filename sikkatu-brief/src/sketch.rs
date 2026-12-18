// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sketch: a DXF drawing on the layers `SKT_*` becomes facts of `site` and `brief`
//! with their source `{kind: sketch, file, handle}`, read by Rust without a language
//! model. The plot (`SKT_PLOT`, one closed LWPOLYLINE) becomes `site.boundary`; the
//! rooms (`SKT_ROOM`, closed LWPOLYLINEs) with their names (`SKT_LABEL`, TEXT or MTEXT
//! inside the contour) become rooms of the program; rooms whose borders run side by
//! side on one storey become neighbours (`prefer`); the side of the plot nearest to
//! `SKT_ENTRY` (a POINT or a short LINE) is the side of the entry; `SKT_NORTH` (a LINE
//! towards north) gives `site.north_angle_deg`. Units come from `$INSUNITS`; without it
//! the drawing is read in millimetres and the size of the plot is checked
//! (`sketch-units-suspect`). The thresholds are in `data/sketch.json`.
//!
//! A storey is the suffix of a layer (PR 3.7): `SKT_ROOM-2`, `SKT_LABEL-2`,
//! `SKT_DOOR-2`, `SKT_WINDOW-2` and `SKT_STAIR-2` are the second storey, a layer without
//! one the first; the plot, the entry and the north belong to the site. A door or a
//! window (`SKT_DOOR`, `SKT_WINDOW`) is a LINE (or an open LWPOLYLINE) along a wall: its
//! middle is the place, its length the width; a stair (`SKT_STAIR`, a closed
//! LWPOLYLINE) goes from its storey to the next. Those are what `plan.from_sketch` builds
//! the plan from; here they only give two warnings (`sketch-opening-off-wall`,
//! `sketch-stair-missing`). A label may carry its kind whatever its language: XDATA of
//! the application `SKT` with the string `kind:<kind>` (SikkatuCAD writes it); else the
//! words of `data/room_names.json` give it.
//!
//! The rooms of the sketch are drawn by the axes of their walls, the program counts the
//! area inside them: the area a room gets is its contour less half of a wall along each
//! side (an outside wall where no room of the storey lies across the side, a partition
//! where one does; `data/walls.json`), and its band is that area with every side moved in
//! and out by the tolerance of the plan from the sketch (`data/sketch_plan.json`): the
//! plan built from the sketch holds it whatever the walls snap to. The rooms of a storey
//! give the storeys of the house, their areas the area of the house.
//!
//! A label is data: its text is cleaned (no `<`, `>`, braces or control characters,
//! at most `label_max_chars`) before it becomes the name of a room, and the request to
//! the language model holds such names only inside its data block (`brief-parse`).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use acadrust::entities::mtext_format::parse_mtext;
use acadrust::entities::{
    EntityType, Line, LwPolyline, LwVertex, Point, Text, TextHorizontalAlignment,
};
use acadrust::tables::{AppId, Layer};
use acadrust::types::{Color, DxfVersion, Vector3};
use acadrust::xdata::{ExtendedDataRecord, XDataValue};
use acadrust::{CadDocument, DxfReader, DxfWriter};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_geom::{difference, intersection, Poly, Pt};
use sikkatu_model::catalog::sketch_plan_rules;
use sikkatu_model::program::plan_rules;
use sikkatu_model::{
    sha256_hex, Adjacency, AdjacencyRule, AreaRange, Code, Deg, Fact, InputFile, Issue,
    ProgramLevel, ProgramRoom, Project, Real, RoomKind, Side, Source, SpcId, Xy,
};

use crate::apply::{changed, defaults_of, fit_site, name_rooms, next, to_value, Applied, Lang};
use crate::data::{kind_key, room_of_word};

/// The layers this reading knows.
pub const LAYERS: [&str; 8] = [
    "SKT_PLOT",
    "SKT_ROOM",
    "SKT_LABEL",
    "SKT_ENTRY",
    "SKT_NORTH",
    "SKT_DOOR",
    "SKT_WINDOW",
    "SKT_STAIR",
];

/// The layers that carry a storey as a suffix (`SKT_ROOM-2`).
pub const STOREY_LAYERS: [&str; 5] = [
    "SKT_ROOM",
    "SKT_LABEL",
    "SKT_DOOR",
    "SKT_WINDOW",
    "SKT_STAIR",
];

/// The highest storey a suffix names.
pub const STOREYS_MAX: u8 = 9;

/// The application of the XDATA of a label (`kind:<kind>`).
pub const XDATA_APP: &str = "SKT";

/// `$INSUNITS` of millimetres.
const INSUNITS_MM: i16 = 4;

/// `mm` in the texts.
const MM: &str = "\u{43c}\u{43c}";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchData {
    #[allow(dead_code)]
    note: String,
    pub plot_min_mm: i64,
    pub plot_max_mm: i64,
    pub gap_mm: i64,
    pub outside_m2: f64,
    pub overlap_share: f64,
    pub near_mm: f64,
    pub shared_mm: f64,
    pub parallel_deg: f64,
    pub label_max_chars: usize,
    pub text_mm: f64,
    pub texts: SketchTexts,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchTexts {
    pub no_label: String,
    /// `{area}`.
    pub area: String,
    pub unknown: String,
}

/// `data/sketch.json`.
pub fn sketch_data() -> &'static SketchData {
    static D: OnceLock<SketchData> = OnceLock::new();
    D.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/sketch.json"))
            .expect("data/sketch.json fits SketchData")
    })
}

/// The layer of `base` on `storey` (1 has no suffix; the site's layers never have one).
pub fn layer_name(base: &str, storey: u8) -> String {
    if storey <= 1 || !STOREY_LAYERS.contains(&base) {
        base.to_string()
    } else {
        format!("{base}-{storey}")
    }
}

/// The layer of the sketch and the storey a layer name stands for, case ignored; `None`
/// for any other layer.
pub fn split_layer(name: &str) -> Option<(&'static str, u8)> {
    let up = name.trim().to_ascii_uppercase();
    for base in LAYERS {
        if up == base {
            return Some((base, 1));
        }
        if !STOREY_LAYERS.contains(&base) {
            continue;
        }
        let n = up
            .strip_prefix(base)
            .and_then(|r| r.strip_prefix('-'))
            .and_then(|r| r.parse::<u8>().ok());
        if let Some(n) = n.filter(|n| (1..=STOREYS_MAX).contains(n)) {
            return Some((base, n));
        }
    }
    None
}

/// A contour of the sketch: its DXF handle, its storey (1 for the plot), its vertices in
/// millimetres, and the gap between its ends when the polyline is not closed (0 when it
/// is).
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub handle: String,
    pub storey: u8,
    pub pts: Vec<Pt>,
    pub gap_mm: i64,
}

impl Contour {
    pub fn poly(&self) -> Poly {
        Poly::new(self.pts.clone())
    }

    /// Area, m².
    pub fn area_m2(&self) -> f64 {
        self.poly().area() as f64 / 1e6
    }

    fn closed(&self) -> bool {
        self.gap_mm <= sketch_data().gap_mm && self.pts.len() >= 3
    }

    /// Closed and not crossing itself.
    pub fn good(&self) -> bool {
        self.closed() && !self.poly().self_intersects()
    }
}

/// A text of `SKT_LABEL`, with the kind its XDATA names.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub handle: String,
    pub storey: u8,
    pub text: String,
    pub at: Pt,
    pub kind: Option<RoomKind>,
}

/// A point of `SKT_ENTRY` (a LINE gives its middle).
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub handle: String,
    pub at: Pt,
}

/// A LINE of `SKT_NORTH`, from its start towards north.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrow {
    pub handle: String,
    pub from: (f64, f64),
    pub to: (f64, f64),
}

/// A door or a window of the sketch: the ends of its line.
#[derive(Clone, Debug, PartialEq)]
pub struct OpeningMark {
    pub handle: String,
    pub storey: u8,
    pub door: bool,
    pub a: Pt,
    pub b: Pt,
}

impl OpeningMark {
    /// The middle of the line.
    pub fn mid(&self) -> (f64, f64) {
        (
            (self.a.x + self.b.x) as f64 / 2.0,
            (self.a.y + self.b.y) as f64 / 2.0,
        )
    }

    /// The length of the line, mm.
    pub fn len(&self) -> f64 {
        let (dx, dy) = ((self.b.x - self.a.x) as f64, (self.b.y - self.a.y) as f64);
        (dx * dx + dy * dy).sqrt()
    }

    /// No length.
    pub fn is_empty(&self) -> bool {
        self.a == self.b
    }
}

/// What the sketch holds on its layers, in millimetres of its frame, in the order of
/// the file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sketch {
    /// `$INSUNITS` as read (0 when absent).
    pub insunits: i16,
    /// Millimetres per unit of the drawing.
    pub scale: f64,
    pub plots: Vec<Contour>,
    pub rooms: Vec<Contour>,
    pub labels: Vec<Label>,
    pub entries: Vec<Mark>,
    pub norths: Vec<Arrow>,
    pub openings: Vec<OpeningMark>,
    pub stairs: Vec<Contour>,
}

impl Sketch {
    /// The storeys that have rooms, lowest first.
    pub fn storeys(&self) -> Vec<u8> {
        let mut v: Vec<u8> = self.rooms.iter().map(|r| r.storey).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

/// Why a file is not a sketch.
#[derive(Clone, Debug, PartialEq)]
pub struct SketchError(pub String);

/// Millimetres per unit of `$INSUNITS`; unknown and unitless drawings are millimetres.
pub fn scale_of(insunits: i16) -> f64 {
    match insunits {
        1 => 25.4,
        2 => 304.8,
        5 => 10.0,
        6 => 1000.0,
        14 => 100.0,
        _ => 1.0,
    }
}

fn handle_text(h: acadrust::Handle) -> String {
    format!("{:X}", h.value())
}

/// A whole millimetre of a coordinate; `None` beyond the range of the geometry.
fn to_mm(v: f64, scale: f64) -> Option<i64> {
    let x = (v * scale).round();
    (x.is_finite() && x.abs() <= sikkatu_geom::MAX_COORD_MM as f64).then_some(x as i64)
}

/// The text of a label as it may become a name: no markup, no `<`, `>`, braces or
/// control characters, single spaces, at most `label_max_chars` characters.
pub fn clean_label(text: &str) -> String {
    let kept: String = text
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | '{' | '}') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    words
        .join(" ")
        .chars()
        .take(sketch_data().label_max_chars)
        .collect()
}

fn contour(pl: &LwPolyline, scale: f64, storey: u8) -> Option<Contour> {
    let mut pts: Vec<Pt> = Vec::new();
    for v in &pl.vertices {
        let p = Pt::new(to_mm(v.location.x, scale)?, to_mm(v.location.y, scale)?);
        if pts.last() != Some(&p) {
            pts.push(p);
        }
    }
    if pts.len() >= 2 && pts.first() == pts.last() {
        pts.pop();
    }
    let gap_mm = if pl.is_closed || pts.len() < 2 {
        0
    } else {
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        let (dx, dy) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
        (dx * dx + dy * dy).sqrt().round() as i64
    };
    Some(Contour {
        handle: handle_text(pl.common.handle),
        storey,
        pts,
        gap_mm,
    })
}

/// The kind of room a key of `data/room_kinds.json` names (`living`, ...).
pub fn kind_of_key(key: &str) -> Option<RoomKind> {
    serde_json::from_value(json!(key.trim().to_ascii_lowercase())).ok()
}

/// The kind the XDATA `SKT` of an entity names (`kind:<kind>`).
fn xdata_kind(e: &EntityType) -> Option<RoomKind> {
    let rec = e.common().extended_data.get_record(XDATA_APP)?;
    rec.values.iter().find_map(|v| match v {
        XDataValue::String(s) => s.trim().strip_prefix("kind:").and_then(kind_of_key),
        _ => None,
    })
}

/// Reads the layers `SKT_*` of a DXF file. A file that does not read as DXF, or a
/// coordinate beyond 10 km, is an error; everything else is a finding of [`check`].
pub fn read(bytes: &[u8]) -> Result<Sketch, SketchError> {
    let data = bytes.to_vec();
    // A broken file must not take the program down with it.
    let doc = std::panic::catch_unwind(move || {
        DxfReader::from_reader(std::io::Cursor::new(data)).and_then(|r| r.read())
    })
    .map_err(|_| SketchError("the DXF reader failed on this file".into()))?
    .map_err(|e| SketchError(e.to_string().chars().take(200).collect()))?;
    from_doc(&doc)
}

fn from_doc(doc: &CadDocument) -> Result<Sketch, SketchError> {
    let insunits = doc.header.insertion_units;
    let scale = scale_of(insunits);
    let far = |h: &str| SketchError(format!("entity {h}: a coordinate beyond 10 km"));
    let mut s = Sketch {
        insunits,
        scale,
        ..Sketch::default()
    };
    for e in doc.model_space_entities() {
        let Some((layer, storey)) = split_layer(&e.common().layer) else {
            continue;
        };
        let handle = handle_text(e.common().handle);
        let pt = |x: f64, y: f64| -> Result<Pt, SketchError> {
            Ok(Pt::new(
                to_mm(x, scale).ok_or_else(|| far(&handle))?,
                to_mm(y, scale).ok_or_else(|| far(&handle))?,
            ))
        };
        match (layer, e) {
            ("SKT_PLOT", EntityType::LwPolyline(pl)) => {
                s.plots
                    .push(contour(pl, scale, 1).ok_or_else(|| far(&handle))?);
            }
            ("SKT_ROOM", EntityType::LwPolyline(pl)) => {
                s.rooms
                    .push(contour(pl, scale, storey).ok_or_else(|| far(&handle))?);
            }
            ("SKT_STAIR", EntityType::LwPolyline(pl)) => {
                s.stairs
                    .push(contour(pl, scale, storey).ok_or_else(|| far(&handle))?);
            }
            ("SKT_LABEL", EntityType::Text(t)) => {
                let at = pt(t.insertion_point.x, t.insertion_point.y)?;
                s.labels.push(Label {
                    handle,
                    storey,
                    text: clean_label(&t.value),
                    at,
                    kind: xdata_kind(e),
                });
            }
            ("SKT_LABEL", EntityType::MText(t)) => {
                let at = pt(t.insertion_point.x, t.insertion_point.y)?;
                let plain = parse_mtext(&t.value, true).to_plain_text();
                s.labels.push(Label {
                    handle,
                    storey,
                    text: clean_label(&plain),
                    at,
                    kind: xdata_kind(e),
                });
            }
            ("SKT_ENTRY", EntityType::Point(p)) => {
                let at = pt(p.location.x, p.location.y)?;
                s.entries.push(Mark { handle, at });
            }
            ("SKT_ENTRY", EntityType::Line(l)) => {
                let at = pt((l.start.x + l.end.x) / 2.0, (l.start.y + l.end.y) / 2.0)?;
                s.entries.push(Mark { handle, at });
            }
            ("SKT_NORTH", EntityType::Line(l)) => {
                s.norths.push(Arrow {
                    handle,
                    from: (l.start.x * scale, l.start.y * scale),
                    to: (l.end.x * scale, l.end.y * scale),
                });
            }
            ("SKT_DOOR" | "SKT_WINDOW", EntityType::Line(l)) => {
                let a = pt(l.start.x, l.start.y)?;
                let b = pt(l.end.x, l.end.y)?;
                s.openings.push(OpeningMark {
                    handle,
                    storey,
                    door: layer == "SKT_DOOR",
                    a,
                    b,
                });
            }
            ("SKT_DOOR" | "SKT_WINDOW", EntityType::LwPolyline(pl)) => {
                let (Some(first), Some(last)) = (pl.vertices.first(), pl.vertices.last()) else {
                    continue;
                };
                let a = pt(first.location.x, first.location.y)?;
                let b = pt(last.location.x, last.location.y)?;
                s.openings.push(OpeningMark {
                    handle,
                    storey,
                    door: layer == "SKT_DOOR",
                    a,
                    b,
                });
            }
            _ => {}
        }
    }
    Ok(s)
}

/// The label of a room: the first label of its storey (in the order of the file) whose
/// point lies inside the contour.
pub fn label_of(s: &Sketch, room: &Contour) -> Option<usize> {
    let poly = room.poly();
    s.labels
        .iter()
        .position(|l| l.storey == room.storey && poly.contains(l.at))
}

/// The kind a label names, by the words of `data/room_names.json`: the first word of
/// the label the table knows.
pub fn kind_of_label(text: &str) -> Option<RoomKind> {
    text.split_whitespace()
        .find_map(|w| {
            room_of_word(w.trim_matches(|c: char| {
                !c.is_alphanumeric() && c != '-' && !crate::data::unspaced(c)
            }))
        })
        .map(|(k, _)| k)
}

/// The kind of room `i` of the sketch: what the XDATA of its label says, else its words.
pub fn room_kind(s: &Sketch, i: usize) -> Option<RoomKind> {
    let l = &s.labels[label_of(s, &s.rooms[i])?];
    l.kind.or_else(|| kind_of_label(&l.text))
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// The distance from `p` to the segment `a`-`b`, mm.
fn to_segment(p: (f64, f64), a: Pt, b: Pt) -> f64 {
    let (ax, ay, bx, by) = (a.x as f64, a.y as f64, b.x as f64, b.y as f64);
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 {
        0.0
    } else {
        (((p.0 - ax) * dx + (p.1 - ay) * dy) / l2).clamp(0.0, 1.0)
    };
    let (qx, qy) = (ax + t * dx - p.0, ay + t * dy - p.1);
    (qx * qx + qy * qy).sqrt()
}

/// The findings of a sketch: errors (`sketch-units-suspect`, `sketch-open-contour`,
/// `sketch-self-intersect`) stop its reading, and a plot of a suspect size is the only
/// finding (in wrong units every measure is wrong); warnings (`sketch-room-outside-plot`,
/// `sketch-room-overlap` on one storey, `sketch-label-unknown`,
/// `sketch-opening-off-wall`, `sketch-stair-missing`) go with the facts.
pub fn check(s: &Sketch) -> Vec<Issue> {
    let d = sketch_data();
    let mut out = Vec::new();
    if let Some(plot) = s.plots.first() {
        if let (Some(w), Some(h)) = (
            plot.pts
                .iter()
                .map(|p| p.x)
                .max()
                .zip(plot.pts.iter().map(|p| p.x).min()),
            plot.pts
                .iter()
                .map(|p| p.y)
                .max()
                .zip(plot.pts.iter().map(|p| p.y).min()),
        ) {
            let (w, h) = (w.0 - w.1, h.0 - h.1);
            let side = w.max(h);
            if side < d.plot_min_mm || side > d.plot_max_mm {
                out.push(
                    Issue::new(
                        Code::SketchUnitsSuspect,
                        ids(&[&plot.handle]),
                        &[("detail", format!("{w} \u{d7} {h} {MM}"))],
                    )
                    .with_data("insunits", json!(s.insunits)),
                );
                // In wrong units every other measure is wrong too: this one is enough.
                return out;
            }
        }
    }
    let contours = s
        .plots
        .iter()
        .take(1)
        .chain(s.rooms.iter())
        .chain(s.stairs.iter());
    for c in contours {
        if !c.closed() {
            out.push(
                Issue::new(
                    Code::SketchOpenContour,
                    ids(&[&c.handle]),
                    &[("detail", format!("{} {MM}", c.gap_mm))],
                )
                .with_data("gap_mm", json!(c.gap_mm)),
            );
        } else if c.poly().self_intersects() {
            out.push(Issue::new(
                Code::SketchSelfIntersect,
                ids(&[&c.handle]),
                &[],
            ));
        }
    }
    let plot = s.plots.first().filter(|c| c.good());
    let rooms: Vec<&Contour> = s.rooms.iter().filter(|c| c.good()).collect();
    if let Some(plot) = plot {
        for r in &rooms {
            let outside = difference(&r.poly(), &plot.poly())
                .map(|g| g.area() as f64 / 1e6)
                .unwrap_or(0.0);
            if outside > d.outside_m2 {
                out.push(
                    Issue::new(Code::SketchRoomOutsidePlot, ids(&[&r.handle]), &[])
                        .with_data("outside_m2", json!(round_to(outside, 100.0))),
                );
            }
        }
    }
    for (i, a) in rooms.iter().enumerate() {
        for b in rooms[i + 1..].iter().filter(|b| b.storey == a.storey) {
            let common = intersection(&a.poly(), &b.poly())
                .map(|g| g.area() as f64 / 1e6)
                .unwrap_or(0.0);
            let smaller = a.area_m2().min(b.area_m2());
            if smaller > 0.0 && common > d.overlap_share * smaller {
                out.push(
                    Issue::new(Code::SketchRoomOverlap, ids(&[&a.handle, &b.handle]), &[])
                        .with_data("common_m2", json!(round_to(common, 100.0))),
                );
            }
        }
    }
    // Every room one caption inside, of a kind the words or its XDATA name; the codes
    // are those SikkatuCAD gives while drawing (its `sketch` check), so the person reads
    // the same remark in both programs.
    for r in &rooms {
        let poly = r.poly();
        let inside: Vec<usize> = (0..s.labels.len())
            .filter(|&l| s.labels[l].storey == r.storey && poly.contains(s.labels[l].at))
            .collect();
        match inside.as_slice() {
            [] => out.push(Issue::new(Code::SketchLabelMissing, ids(&[&r.handle]), &[])),
            [l] if s.labels[*l].kind.is_some() || kind_of_label(&s.labels[*l].text).is_some() => {}
            [l] => out.push(Issue::new(
                Code::SketchLabelUnknown,
                ids(&[&r.handle, &s.labels[*l].handle]),
                &[("detail", s.labels[*l].text.clone())],
            )),
            many => {
                let mut handles = vec![r.handle.as_str()];
                handles.extend(many.iter().map(|&l| s.labels[l].handle.as_str()));
                out.push(
                    Issue::new(
                        Code::SketchLabelMany,
                        ids(&handles),
                        &[("detail", s.labels[many[0]].text.clone())],
                    )
                    .with_data("taken", json!(s.labels[many[0]].handle)),
                );
            }
        }
    }
    // A door or a window lies along a side of a room of its storey.
    let sp = sketch_plan_rules();
    let reach = sp.opening_reach_mm as f64;
    for o in &s.openings {
        let near = rooms.iter().filter(|r| r.storey == o.storey).any(|r| {
            let n = r.pts.len();
            (0..n).any(|k| to_segment(o.mid(), r.pts[k], r.pts[(k + 1) % n]) <= reach)
        });
        if !near {
            let what = if o.door {
                &sp.texts.door
            } else {
                &sp.texts.window
            };
            out.push(
                Issue::new(
                    Code::SketchOpeningOffWall,
                    ids(&[&o.handle]),
                    &[("detail", what.clone()), ("reach", reach.to_string())],
                )
                .with_data("storey", json!(o.storey)),
            );
        }
    }
    // A stair from every storey with rooms above it: its own layer, or a room of a stair.
    let storeys = s.storeys();
    for &k in &storeys {
        if !storeys.contains(&(k + 1)) {
            continue;
        }
        let drawn = s.stairs.iter().any(|c| c.storey == k)
            || (0..s.rooms.len())
                .any(|i| s.rooms[i].storey == k && room_kind(s, i) == Some(RoomKind::Stair));
        if !drawn {
            out.push(Issue::new(
                Code::SketchStairMissing,
                Vec::new(),
                &[("from", k.to_string()), ("to", (k + 1).to_string())],
            ));
        }
    }
    out
}

fn round_to(x: f64, per: f64) -> f64 {
    (x * per).round() / per
}

/// The parts of the side `p`-`q` (as distances from `p`, mm) that a parallel side of `b`
/// runs along within `near_mm`, unioned.
fn covered_by(p: (f64, f64), q: (f64, f64), b: &Contour) -> Vec<(f64, f64)> {
    let d = sketch_data();
    let sin_tol = libm::sin(d.parallel_deg.to_radians());
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 {
        return Vec::new();
    }
    let (ux, uy) = (dx / len, dy / len);
    let mut covered: Vec<(f64, f64)> = Vec::new();
    let n = b.pts.len();
    for i in 0..n {
        let (r, s) = (b.pts[i], b.pts[(i + 1) % n]);
        let (r, s) = ((r.x as f64, r.y as f64), (s.x as f64, s.y as f64));
        let (ex, ey) = (s.0 - r.0, s.1 - r.1);
        let elen = (ex * ex + ey * ey).sqrt();
        if elen == 0.0 || (ux * ey - uy * ex).abs() / elen > sin_tol {
            continue;
        }
        let along = |x: (f64, f64)| (x.0 - p.0) * ux + (x.1 - p.1) * uy;
        let across = |x: (f64, f64)| ((x.0 - p.0) * uy - (x.1 - p.1) * ux).abs();
        if across(r).max(across(s)) > d.near_mm {
            continue;
        }
        let (t0, t1) = (along(r), along(s));
        let lo = t0.min(t1).max(0.0);
        let hi = t0.max(t1).min(len);
        if hi > lo {
            covered.push((lo, hi));
        }
    }
    union_of(covered)
}

/// A union of intervals, sorted.
fn union_of(mut v: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    v.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (lo, hi) in v {
        match out.last_mut() {
            Some(last) if lo <= last.1 => last.1 = last.1.max(hi),
            _ => out.push((lo, hi)),
        }
    }
    out
}

fn total(v: &[(f64, f64)]) -> f64 {
    v.iter().map(|(a, b)| b - a).sum()
}

fn sides(c: &Contour) -> Vec<((f64, f64), (f64, f64))> {
    let n = c.pts.len();
    (0..n)
        .map(|i| {
            let (p, q) = (c.pts[i], c.pts[(i + 1) % n]);
            ((p.x as f64, p.y as f64), (q.x as f64, q.y as f64))
        })
        .collect()
}

/// The length of the border of `a` that runs within `near_mm` of the border of `b`,
/// side against parallel side, millimetres.
fn shared_mm(a: &Contour, b: &Contour) -> f64 {
    sides(a)
        .into_iter()
        .map(|(p, q)| total(&covered_by(p, q, b)))
        .sum()
}

/// The neighbours among the rooms (indices into `s.rooms`, `i < j`): rooms of one storey
/// the border of either of which runs within `near_mm` of the other on at least
/// `shared_mm`.
pub fn neighbours(s: &Sketch) -> Vec<(usize, usize)> {
    let d = sketch_data();
    let mut out = Vec::new();
    for i in 0..s.rooms.len() {
        for j in i + 1..s.rooms.len() {
            let (a, b) = (&s.rooms[i], &s.rooms[j]);
            if a.storey != b.storey || a.pts.len() < 3 || b.pts.len() < 3 {
                continue;
            }
            if shared_mm(a, b).max(shared_mm(b, a)) >= d.shared_mm {
                out.push((i, j));
            }
        }
    }
    out
}

/// The area of room `i` inside its walls and its band, m²: (min, target, max). Each side
/// loses half of the wall along it (a partition where a closed room lies across it, an
/// outside wall where an open room or nothing does; an open room has a wall only toward
/// a closed one), and the band moves every side in and out by `tolerance_mm` more.
pub fn net_band(s: &Sketch, i: usize, kinds: &[RoomKind]) -> (f64, f64, f64) {
    let rules = plan_rules();
    let (he, hi) = (
        rules.wall_external_mm as f64 / 2.0,
        rules.wall_internal_mm as f64 / 2.0,
    );
    let tol = sketch_plan_rules().tolerance_mm as f64;
    let room = &s.rooms[i];
    let poly = room.poly().to_ccw();
    let c = Contour {
        pts: poly.points().to_vec(),
        ..room.clone()
    };
    let open = |k: usize| rules.is_open(kinds[k]);
    let me_open = open(i);
    let others: Vec<usize> = (0..s.rooms.len())
        .filter(|&j| j != i && s.rooms[j].storey == room.storey && s.rooms[j].pts.len() >= 3)
        .collect();
    let sd = sides(&c);
    // Half the wall of each side, mm.
    let half: Vec<f64> = sd
        .iter()
        .map(|&(p, q)| {
            let len = ((q.0 - p.0) * (q.0 - p.0) + (q.1 - p.1) * (q.1 - p.1)).sqrt();
            if len == 0.0 {
                return 0.0;
            }
            let mut closed: Vec<(f64, f64)> = Vec::new();
            let mut opened: Vec<(f64, f64)> = Vec::new();
            for &j in &others {
                let parts = covered_by(p, q, &s.rooms[j]);
                if open(j) {
                    opened.extend(parts);
                } else {
                    closed.extend(parts);
                }
            }
            let closed = union_of(closed);
            let lc = total(&closed);
            let lo =
                (total(&union_of(opened.iter().chain(&closed).copied().collect())) - lc).max(0.0);
            let lu = (len - lc - lo).max(0.0);
            let sum = if me_open {
                lc * he
            } else {
                lc * hi + lo * he + lu * he
            };
            sum / len
        })
        .collect();
    let n = sd.len();
    let area = c.poly().area() as f64;
    let net = |d: f64| -> f64 {
        let mut a = area;
        for (k, &(p, q)) in sd.iter().enumerate() {
            let len = ((q.0 - p.0) * (q.0 - p.0) + (q.1 - p.1) * (q.1 - p.1)).sqrt();
            a -= len * (half[k] + d);
        }
        // The corners: a convex one gives back the square the two strips share, a
        // reflex one takes one more.
        for k in 0..n {
            let prev = (k + n - 1) % n;
            let (a0, a1) = sd[prev];
            let (_, b1) = sd[k];
            let cross = (a1.0 - a0.0) * (b1.1 - a1.1) - (a1.1 - a0.1) * (b1.0 - a1.0);
            let sign = if cross > 0.0 {
                1.0
            } else if cross < 0.0 {
                -1.0
            } else {
                0.0
            };
            a += sign * (half[prev] + d) * (half[k] + d);
        }
        a.max(0.0) / 1e6
    };
    let floor = |x: f64| (x * 10.0).floor() / 10.0;
    let ceil = |x: f64| (x * 10.0).ceil() / 10.0;
    (floor(net(tol)), tenth(net(0.0)), ceil(net(-tol)))
}

/// The names of the rooms as the graph of `tests/sketch/s01.graph.json` gives them:
/// the label, or nothing.
pub fn room_names(s: &Sketch) -> Vec<String> {
    s.rooms
        .iter()
        .map(|r| {
            label_of(s, r)
                .map(|l| s.labels[l].text.clone())
                .unwrap_or_default()
        })
        .collect()
}

/// The pairs of neighbours by name, each pair and the list sorted.
pub fn graph(s: &Sketch) -> Vec<[String; 2]> {
    let names = room_names(s);
    let mut out: Vec<[String; 2]> = neighbours(s)
        .into_iter()
        .map(|(i, j)| {
            let (a, b) = (names[i].clone(), names[j].clone());
            if a <= b {
                [a, b]
            } else {
                [b, a]
            }
        })
        .collect();
    out.sort();
    out
}

/// The angle of true north from the project Y axis, counter-clockwise positive, degrees
/// to a tenth.
pub fn north_angle_deg(a: &Arrow) -> Option<f64> {
    let (dx, dy) = (a.to.0 - a.from.0, a.to.1 - a.from.1);
    if dx == 0.0 && dy == 0.0 {
        return None;
    }
    let deg = libm::atan2(-dx, dy).to_degrees();
    Some((deg * 10.0).round() / 10.0)
}

/// The side of the plot nearest to `at`: its index and the side of the frame it faces.
pub fn entry_side(plot: &Contour, at: Pt) -> (usize, Side) {
    let poly = plot.poly().to_ccw();
    let pts = poly.points();
    let n = pts.len();
    let dist = |a: Pt, b: Pt| -> f64 {
        let (ax, ay, bx, by) = (a.x as f64, a.y as f64, b.x as f64, b.y as f64);
        let (px, py) = (at.x as f64, at.y as f64);
        let (dx, dy) = (bx - ax, by - ay);
        let l2 = dx * dx + dy * dy;
        let t = if l2 == 0.0 {
            0.0
        } else {
            (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0)
        };
        let (qx, qy) = (ax + t * dx - px, ay + t * dy - py);
        qx * qx + qy * qy
    };
    let mut best = 0;
    for i in 1..n {
        if dist(pts[i], pts[(i + 1) % n]) < dist(pts[best], pts[(best + 1) % n]) {
            best = i;
        }
    }
    let (a, b) = (pts[best], pts[(best + 1) % n]);
    // The outer normal of a side of a counter-clockwise contour is (dy, -dx).
    let (nx, ny) = ((b.y - a.y) as f64, -((b.x - a.x) as f64));
    let side = if nx.abs() > ny.abs() {
        if nx > 0.0 {
            Side::E
        } else {
            Side::W
        }
    } else if ny > 0.0 {
        Side::N
    } else {
        Side::S
    };
    // The index in the order of the file.
    let file_index = plot.pts.iter().position(|p| *p == a).unwrap_or(best);
    (file_index, side)
}

/// Where the centre of a room lies in the box of the plot: `N`, `S`, `E`, `W` or `C`
/// (the middle third both ways), `NE` and so on at the corners.
pub fn position(plot: &Contour, room: &Contour) -> String {
    let xs = plot.pts.iter().map(|p| p.x);
    let ys = plot.pts.iter().map(|p| p.y);
    let (x0, x1) = (xs.clone().min().unwrap_or(0), xs.max().unwrap_or(0));
    let (y0, y1) = (ys.clone().min().unwrap_or(0), ys.max().unwrap_or(0));
    let n = room.pts.len().max(1) as f64;
    let cx = room.pts.iter().map(|p| p.x as f64).sum::<f64>() / n;
    let cy = room.pts.iter().map(|p| p.y as f64).sum::<f64>() / n;
    let third = |v: f64, lo: i64, hi: i64| -> i8 {
        let span = (hi - lo) as f64;
        if span <= 0.0 {
            0
        } else if v < lo as f64 + span / 3.0 {
            -1
        } else if v > hi as f64 - span / 3.0 {
            1
        } else {
            0
        }
    };
    let ns = match third(cy, y0, y1) {
        1 => "N",
        -1 => "S",
        _ => "",
    };
    let ew = match third(cx, x0, x1) {
        1 => "E",
        -1 => "W",
        _ => "",
    };
    let s = format!("{ns}{ew}");
    if s.is_empty() {
        "C".into()
    } else {
        s
    }
}

fn source(file: &str, handle: &str) -> Source {
    Source::Sketch {
        file: file.to_string(),
        handle: handle.to_string(),
    }
}

fn tenth(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// A room of the sketch as the program sees it.
struct SketchRoom {
    handle: String,
    storey: u8,
    kind: RoomKind,
    name: String,
    band: (f64, f64, f64),
}

/// Writes the facts of a sketch without errors into the model: the plot, the north,
/// the side of the entry, the storeys and the rooms with their storeys and their areas
/// inside the walls, the area of the house; `meta.sketch` names the file and the hash
/// of its `bytes`. The rooms of a kind the sketch has replace the rooms of that kind
/// (their ids kept in order, as a reply that names a kind does, `apply`); rooms that an
/// earlier sketch gave and this one does not go; rooms of the user's words of other
/// kinds stay. The area of the house the user named stays; one an earlier sketch gave
/// follows this one.
pub fn apply_sketch(p: &mut Project, s: &Sketch, file: &str, bytes: &[u8]) -> Applied {
    let before = (to_value(&p.site), to_value(&p.brief));
    let mut out = Applied::default();
    let plot = s.plots.first();
    if let Some(plot) = plot {
        let contour: Vec<Xy> = plot.pts.iter().map(|q| Xy::new(q.x, q.y)).collect();
        if p.site.boundary.as_ref().map(|b| &b.value) != Some(&contour) {
            p.site.road_edge = None;
        }
        p.site.boundary = Some(Fact::new(contour, source(file, &plot.handle)));
    }
    if let Some(a) = s.norths.first() {
        if let Some(deg) = north_angle_deg(a) {
            p.site.north_angle_deg = Some(Fact::new(Deg(deg), source(file, &a.handle)));
        }
    }
    if let (Some(plot), Some(e)) = (plot, s.entries.first()) {
        let (_, side) = entry_side(plot, e.at);
        p.brief.entry_side = Some(Fact::new(side, source(file, &e.handle)));
    }
    fit_site(p);

    // The rooms, in the order of the file.
    let kinds: Vec<RoomKind> = (0..s.rooms.len())
        .map(|i| room_kind(s, i).unwrap_or(RoomKind::Other))
        .collect();
    let rooms: Vec<SketchRoom> = s
        .rooms
        .iter()
        .enumerate()
        .map(|(i, r)| SketchRoom {
            handle: r.handle.clone(),
            storey: r.storey,
            kind: kinds[i],
            name: label_of(s, r)
                .map(|l| s.labels[l].text.clone())
                .unwrap_or_default(),
            band: net_band(s, i, &kinds),
        })
        .collect();
    // The storeys, numbered from the lowest the sketch has.
    let storeys = s.storeys();
    let index_of = |storey: u8| storeys.iter().position(|&k| k == storey).unwrap_or(0) as u8;
    if let Some(top) = rooms.iter().find(|r| Some(&r.storey) == storeys.last()) {
        p.brief.levels_count = Some(Fact::new(storeys.len() as u8, source(file, &top.handle)));
    }
    let from_a_sketch = |src: &Source| matches!(src, Source::Sketch { .. });
    if let Some(first) = rooms.first() {
        if p.brief
            .total_area_m2
            .as_ref()
            .is_none_or(|t| from_a_sketch(&t.source))
        {
            let sum: f64 = rooms.iter().map(|r| r.band.1).sum();
            p.brief.total_area_m2 = Some(Fact::new(Real(sum.round()), source(file, &first.handle)));
        }
    }
    let mut seen_kinds: Vec<RoomKind> = Vec::new();
    for r in &rooms {
        if !seen_kinds.contains(&r.kind) {
            seen_kinds.push(r.kind);
        }
    }
    // A room of the sketch whose area the user named in words keeps its contour apart.
    let from_sketch = |r: &ProgramRoom| from_a_sketch(&r.area_m2.source) || r.contour.is_some();
    p.brief
        .program
        .retain(|r| !(from_sketch(r) && !seen_kinds.contains(&r.kind)));
    let mut id_of: Vec<Option<SpcId>> = vec![None; rooms.len()];
    for k in &seen_kinds {
        let mut old: Vec<usize> = (0..p.brief.program.len())
            .filter(|&i| p.brief.program[i].kind == *k)
            .collect();
        old.sort_by(|&a, &b| p.brief.program[a].id.cmp(&p.brief.program[b].id));
        let keep: BTreeMap<SpcId, Vec<Adjacency>> = old
            .iter()
            .map(|&i| {
                let r = &p.brief.program[i];
                let words: Vec<Adjacency> = r
                    .adjacent
                    .iter()
                    .filter(|a| !from_a_sketch(&a.source))
                    .cloned()
                    .collect();
                (r.id.clone(), words)
            })
            .collect();
        let mut ids: Vec<SpcId> = old.iter().map(|&i| p.brief.program[i].id.clone()).collect();
        p.brief.program.retain(|r| r.kind != *k);
        let mine: Vec<usize> = (0..rooms.len()).filter(|&i| rooms[i].kind == *k).collect();
        ids.truncate(mine.len());
        while ids.len() < mine.len() {
            ids.push(SpcId::new(next(p, "spc")));
        }
        for (&i, id) in mine.iter().zip(ids) {
            let r = &rooms[i];
            let (min, target, max) = r.band;
            p.brief.program.push(ProgramRoom {
                id: id.clone(),
                kind: r.kind,
                name: r.name.clone(),
                level: ProgramLevel::Index(index_of(r.storey)),
                area_m2: Fact::new(
                    AreaRange {
                        min: Real(min),
                        target: Real(target),
                        max: Real(max),
                    },
                    source(file, &r.handle),
                ),
                min_width_mm: None,
                adjacent: keep.get(&id).cloned().unwrap_or_default(),
                daylight: None,
                glazing: None,
                ensuite_of: None,
                double_height: None,
                contour: None,
            });
            id_of[i] = Some(id);
        }
    }
    for (i, j) in neighbours(s) {
        let (Some(a), Some(b)) = (id_of[i].clone(), id_of[j].clone()) else {
            continue;
        };
        if let Some(r) = p.brief.program.iter_mut().find(|r| r.id == a) {
            r.adjacent.retain(|x| x.to != b);
            r.adjacent.push(Adjacency {
                to: b,
                rel: AdjacencyRule::Prefer,
                source: source(file, &rooms[j].handle),
            });
        }
    }
    p.brief.program.sort_by(|a, b| a.id.cmp(&b.id));
    let names: String = rooms.iter().map(|r| r.name.as_str()).collect();
    let lang = (!names.is_empty()).then(|| Lang::of(&names));
    name_rooms(p, lang);
    p.meta.sketch = Some(InputFile {
        file: file.to_string(),
        sha256: sha256_hex(bytes),
    });
    out.assumptions.extend(defaults_of(p));
    let after = (to_value(&p.site), to_value(&p.brief));
    out.facts_added = changed(&before, &after);
    out
}

/// What `sketch.read` tells about the rooms: storey, name, kind, area inside the walls,
/// where in the plot, the neighbours by name.
pub fn rooms_report(s: &Sketch) -> Value {
    let names = room_names(s);
    let pairs = neighbours(s);
    let plot = s.plots.first();
    let kinds: Vec<RoomKind> = (0..s.rooms.len())
        .map(|i| room_kind(s, i).unwrap_or(RoomKind::Other))
        .collect();
    let rows: Vec<Value> = s
        .rooms
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let kind = room_kind(s, i).map(kind_key);
            let near: Vec<&str> = pairs
                .iter()
                .filter_map(|&(a, b)| {
                    if a == i {
                        Some(names[b].as_str())
                    } else if b == i {
                        Some(names[a].as_str())
                    } else {
                        None
                    }
                })
                .collect();
            json!({
                "handle": r.handle,
                "storey": r.storey,
                "name": names[i],
                "kind": kind,
                "area_m2": net_band(s, i, &kinds).1,
                "position": plot.map(|pl| position(pl, r)),
                "neighbours": near,
            })
        })
        .collect();
    json!(rows)
}

// ---------------------------------------------------------------- writing

fn new_doc() -> CadDocument {
    let mut doc = CadDocument::with_version(DxfVersion::AC1027);
    doc.header.insertion_units = INSUNITS_MM;
    doc
}

/// The colour of a layer of the sketch (ACI).
fn color_of(base: &str) -> i16 {
    match base {
        "SKT_PLOT" => 3,
        "SKT_ROOM" => 5,
        "SKT_LABEL" => 7,
        "SKT_ENTRY" => 1,
        "SKT_NORTH" => 2,
        "SKT_DOOR" => 30,
        "SKT_WINDOW" => 4,
        "SKT_STAIR" => 6,
        _ => 7,
    }
}

fn ensure_layer(doc: &mut CadDocument, name: &str, color: i16) {
    if doc.layers.iter().any(|l| l.name.eq_ignore_ascii_case(name)) {
        return;
    }
    let mut layer = Layer::new(name);
    layer.color = Color::from_index(color);
    let _ = doc.layers.add(layer);
}

fn polyline(pts: &[(f64, f64)], layer: &str) -> EntityType {
    let mut pl = LwPolyline::new();
    for &(x, y) in pts {
        pl.vertices.push(LwVertex::from_coords(x, y));
    }
    pl.is_closed = true;
    pl.common.layer = layer.to_string();
    EntityType::LwPolyline(pl)
}

fn text(value: &str, x: f64, y: f64, height: f64, layer: &str) -> EntityType {
    let mut t = Text::with_value(value, Vector3::new(x, y, 0.0)).with_height(height);
    t.common.layer = layer.to_string();
    EntityType::Text(t)
}

/// A text centred on its point, for the readback. The first point is where a reader
/// that ignores the alignment starts the text (SikkatuCAD does): half of an estimated
/// width to the left, a letter taken as 0.55 of the height.
fn centred(value: &str, x: f64, y: f64, height: f64, layer: &str) -> EntityType {
    let half = 0.55 * height * value.chars().count() as f64 / 2.0;
    let mut t = Text::with_value(value, Vector3::new(x - half, y, 0.0)).with_height(height);
    t.horizontal_alignment = TextHorizontalAlignment::Center;
    t.alignment_point = Some(Vector3::new(x, y, 0.0));
    t.common.layer = layer.to_string();
    EntityType::Text(t)
}

fn line(a: (f64, f64), b: (f64, f64), layer: &str) -> EntityType {
    let mut l = Line::from_coords(a.0, a.1, 0.0, b.0, b.1, 0.0);
    l.common.layer = layer.to_string();
    EntityType::Line(l)
}

/// `e` with the XDATA `kind:<kind>` of the application `SKT`, registered in `doc`.
fn with_kind(doc: &mut CadDocument, mut e: EntityType, kind: RoomKind) -> EntityType {
    if !doc.app_ids.contains(XDATA_APP) {
        // A record of a table needs a handle of its own: with 0 other readers of DXF
        // refuse the file.
        let mut app = AppId::new(XDATA_APP);
        app.handle = doc.allocate_handle();
        let _ = doc.app_ids.add(app);
    }
    let mut rec = ExtendedDataRecord::new(XDATA_APP);
    rec.add_value(XDataValue::String(format!("kind:{}", kind_key(kind))));
    e.common_mut().extended_data.add_record(rec);
    e
}

fn write(doc: &CadDocument) -> Result<Vec<u8>, SketchError> {
    DxfWriter::new(doc)
        .write_to_vec()
        .map_err(|e| SketchError(e.to_string()))
}

/// One object `sketch.add` draws: its layer (a storey as its suffix: `SKT_ROOM-2`), its
/// points in millimetres of the frame of the sketch, the text of a label and its kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// `SKT_PLOT`, `SKT_ROOM` or `SKT_STAIR` (a closed contour, 3 points or more),
    /// `SKT_LABEL` (one point and `text`), `SKT_ENTRY` (one point), `SKT_NORTH` (two
    /// points, towards north), `SKT_DOOR` or `SKT_WINDOW` (two points along a wall: the
    /// middle is the place, the length the width). `-2` after `SKT_ROOM`, `SKT_LABEL`,
    /// `SKT_DOOR`, `SKT_WINDOW` or `SKT_STAIR` puts the object on the second storey.
    pub layer: String,
    pub points: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// For a label: the kind of the room (`living`, `kitchen`, `bedroom`, ...), whatever
    /// the language of the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// What is wrong with an item: the JSON pointer below the item and the reason.
pub fn item_problem(it: &Item) -> Option<(&'static str, &'static str)> {
    let Some((layer, _)) = split_layer(&it.layer) else {
        return Some(("/layer", "arg-invalid"));
    };
    let n = it.points.len();
    let ok = match layer {
        "SKT_PLOT" | "SKT_ROOM" | "SKT_STAIR" => (3..=1000).contains(&n),
        "SKT_LABEL" | "SKT_ENTRY" => n == 1,
        _ => n == 2,
    };
    if !ok {
        return Some(("/points", "arg-invalid"));
    }
    let far = sikkatu_geom::MAX_COORD_MM as f64;
    if it
        .points
        .iter()
        .flatten()
        .any(|v| !v.is_finite() || v.abs() > far)
    {
        return Some(("/points", "arg-range"));
    }
    match (layer, &it.kind) {
        ("SKT_LABEL", Some(k)) if kind_of_key(k).is_none() => {
            return Some(("/kind", "arg-invalid"))
        }
        (l, Some(_)) if l != "SKT_LABEL" => return Some(("/kind", "arg-unknown")),
        _ => {}
    }
    match (layer, &it.text) {
        ("SKT_LABEL", None) => Some(("/text", "arg-missing")),
        ("SKT_LABEL", Some(t)) if t.trim().is_empty() => Some(("/text", "arg-missing")),
        ("SKT_LABEL", Some(t)) if t.chars().count() > 200 => Some(("/text", "arg-too-long")),
        (l, Some(_)) if l != "SKT_LABEL" => Some(("/text", "arg-unknown")),
        _ => None,
    }
}

/// The sketch `base` (or a new one in millimetres) with `items` drawn on it; the points
/// are millimetres and go into the units of the drawing.
pub fn add(base: Option<&[u8]>, items: &[Item]) -> Result<Vec<u8>, SketchError> {
    let mut doc = match base {
        Some(bytes) => {
            let data = bytes.to_vec();
            std::panic::catch_unwind(move || {
                DxfReader::from_reader(std::io::Cursor::new(data)).and_then(|r| r.read())
            })
            .map_err(|_| SketchError("the DXF reader failed on this file".into()))?
            .map_err(|e| SketchError(e.to_string().chars().take(200).collect()))?
        }
        None => new_doc(),
    };
    let per = scale_of(doc.header.insertion_units);
    for name in [
        "SKT_PLOT",
        "SKT_ROOM",
        "SKT_LABEL",
        "SKT_ENTRY",
        "SKT_NORTH",
    ] {
        ensure_layer(&mut doc, name, color_of(name));
    }
    let height = sketch_data().text_mm / per;
    for it in items {
        let (base, storey) =
            split_layer(&it.layer).ok_or_else(|| SketchError(format!("layer {}", it.layer)))?;
        let name = layer_name(base, storey);
        ensure_layer(&mut doc, &name, color_of(base));
        let pts: Vec<(f64, f64)> = it.points.iter().map(|p| (p[0] / per, p[1] / per)).collect();
        let e = match base {
            "SKT_PLOT" | "SKT_ROOM" | "SKT_STAIR" => polyline(&pts, &name),
            "SKT_LABEL" => {
                let t = text(
                    &clean_label(it.text.as_deref().unwrap_or_default()),
                    pts[0].0,
                    pts[0].1,
                    height,
                    &name,
                );
                match it.kind.as_deref().and_then(kind_of_key) {
                    Some(k) => with_kind(&mut doc, t, k),
                    None => t,
                }
            }
            "SKT_ENTRY" => {
                let mut pt = Point::new();
                pt.location = Vector3::new(pts[0].0, pts[0].1, 0.0);
                pt.common.layer = name.clone();
                EntityType::Point(pt)
            }
            _ => line(pts[0], pts[1], &name),
        };
        doc.add_entity(e).map_err(|e| SketchError(e.to_string()))?;
    }
    write(&doc)
}

/// The sketch drawn back as it was read, for the user to compare in SikkatuCAD: the
/// plot and the rooms of every storey on their layers, each room with its name, kind and
/// area inside the walls (`READ_AREA`), lines between the centres of neighbours
/// (`READ_NEAR`), the doors, the windows and the stairs on their layers, the entry (with
/// a cross on `READ_ENTRY`: a point alone is hard to see) and the north. Millimetres,
/// `$INSUNITS` 4.
pub fn render(s: &Sketch) -> Result<Vec<u8>, SketchError> {
    let d = sketch_data();
    let mut doc = new_doc();
    for name in [
        "SKT_PLOT",
        "SKT_ROOM",
        "SKT_LABEL",
        "SKT_ENTRY",
        "SKT_NORTH",
    ] {
        ensure_layer(&mut doc, name, color_of(name));
    }
    for (name, color) in [("READ_AREA", 4), ("READ_NEAR", 6), ("READ_ENTRY", 1)] {
        ensure_layer(&mut doc, name, color);
    }
    let f = |p: &Pt| (p.x as f64, p.y as f64);
    let centre = |c: &Contour| -> (f64, f64) {
        let n = c.pts.len().max(1) as f64;
        (
            c.pts.iter().map(|p| p.x as f64).sum::<f64>() / n,
            c.pts.iter().map(|p| p.y as f64).sum::<f64>() / n,
        )
    };
    let add = |doc: &mut CadDocument, e: EntityType| -> Result<(), SketchError> {
        if let Some((base, _)) = split_layer(&e.common().layer) {
            let name = e.common().layer.clone();
            ensure_layer(doc, &name, color_of(base));
        }
        doc.add_entity(e)
            .map(|_| ())
            .map_err(|e| SketchError(e.to_string()))
    };
    if let Some(plot) = s.plots.first() {
        let pts: Vec<(f64, f64)> = plot.pts.iter().map(f).collect();
        add(&mut doc, polyline(&pts, "SKT_PLOT"))?;
    }
    let names = room_names(s);
    let kinds: Vec<RoomKind> = (0..s.rooms.len())
        .map(|i| room_kind(s, i).unwrap_or(RoomKind::Other))
        .collect();
    for (i, r) in s.rooms.iter().enumerate() {
        let pts: Vec<(f64, f64)> = r.pts.iter().map(f).collect();
        add(&mut doc, polyline(&pts, &layer_name("SKT_ROOM", r.storey)))?;
        let (cx, cy) = centre(r);
        let kind = room_kind(s, i)
            .map(kind_key)
            .unwrap_or_else(|| d.texts.unknown.clone());
        let name = if names[i].is_empty() {
            d.texts.no_label.clone()
        } else {
            names[i].clone()
        };
        let area = d
            .texts
            .area
            .replace("{area}", &crate::summary::num(net_band(s, i, &kinds).1));
        let label = centred(
            &name,
            cx,
            cy + d.text_mm * 0.75,
            d.text_mm,
            &layer_name("SKT_LABEL", r.storey),
        );
        let label = match room_kind(s, i) {
            Some(k) => with_kind(&mut doc, label, k),
            None => label,
        };
        add(&mut doc, label)?;
        add(
            &mut doc,
            centred(
                &format!("{kind}, {area}"),
                cx,
                cy - d.text_mm * 0.75,
                d.text_mm,
                "READ_AREA",
            ),
        )?;
    }
    for (i, j) in neighbours(s) {
        add(
            &mut doc,
            line(centre(&s.rooms[i]), centre(&s.rooms[j]), "READ_NEAR"),
        )?;
    }
    for o in &s.openings {
        let base = if o.door { "SKT_DOOR" } else { "SKT_WINDOW" };
        add(
            &mut doc,
            line(f(&o.a), f(&o.b), &layer_name(base, o.storey)),
        )?;
    }
    for c in &s.stairs {
        let pts: Vec<(f64, f64)> = c.pts.iter().map(f).collect();
        add(&mut doc, polyline(&pts, &layer_name("SKT_STAIR", c.storey)))?;
    }
    if let Some(e) = s.entries.first() {
        let mut pt = Point::new();
        pt.location = Vector3::new(e.at.x as f64, e.at.y as f64, 0.0);
        pt.common.layer = "SKT_ENTRY".to_string();
        add(&mut doc, EntityType::Point(pt))?;
        let (x, y, r) = (e.at.x as f64, e.at.y as f64, d.text_mm * 2.0);
        add(&mut doc, line((x - r, y - r), (x + r, y + r), "READ_ENTRY"))?;
        add(&mut doc, line((x - r, y + r), (x + r, y - r), "READ_ENTRY"))?;
    }
    if let Some(a) = s.norths.first() {
        add(&mut doc, line(a.from, a.to, "SKT_NORTH"))?;
    }
    write(&doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/sketch")
    }

    fn sketch(name: &str) -> Sketch {
        let bytes = fs::read(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        read(&bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }

    fn codes(s: &Sketch) -> Vec<String> {
        let mut c: Vec<String> = check(s)
            .iter()
            .map(|i| i.code.as_str().to_string())
            .collect();
        c.sort();
        c.dedup();
        c
    }

    #[test]
    fn sketch_samples_give_their_codes_and_no_others() {
        let cases = [
            ("s01.dxf", vec![]),
            ("s02.dxf", vec!["sketch-units-suspect"]),
            ("s03.dxf", vec!["sketch-open-contour"]),
            ("s04.dxf", vec!["sketch-self-intersect"]),
            ("s05.dxf", vec!["sketch-room-outside-plot"]),
            ("s06.dxf", vec!["sketch-label-unknown"]),
        ];
        for (name, want) in cases {
            let s = sketch(name);
            assert_eq!(codes(&s), want, "{name}: {:?}", check(&s));
        }
    }

    #[test]
    fn sketch_s01_gives_the_reference_graph() {
        let s = sketch("s01.dxf");
        let text = fs::read_to_string(dir().join("s01.graph.json")).unwrap();
        let want: Value = serde_json::from_str(&text).unwrap();
        let want: Vec<[String; 2]> = serde_json::from_value(want["pairs"].clone()).unwrap();
        assert_eq!(graph(&s), want);
        assert_eq!(s.insunits, INSUNITS_MM);
    }

    #[test]
    fn sketch_facts_carry_file_and_handle() {
        let s = sketch("s01.dxf");
        let mut p = Project::new(
            sikkatu_model::Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
            sikkatu_model::Title::parse("t").unwrap(),
            sikkatu_model::Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
        );
        let a = apply_sketch(&mut p, &s, "inputs/sketch.dxf", b"bytes");
        assert!(
            a.facts_added.contains(&"site.boundary".to_string()),
            "{a:?}"
        );
        let b = p.site.boundary.as_ref().unwrap();
        assert!(matches!(&b.source, Source::Sketch { file, handle }
            if file == "inputs/sketch.dxf" && *handle == s.plots[0].handle));
        let from_sketch: Vec<&ProgramRoom> = p
            .brief
            .program
            .iter()
            .filter(|r| matches!(r.area_m2.source, Source::Sketch { .. }))
            .collect();
        assert_eq!(from_sketch.len(), s.rooms.len());
        assert!(from_sketch
            .iter()
            .all(|r| r.level == ProgramLevel::Index(0)));
        assert!(from_sketch.iter().any(|r| !r.adjacent.is_empty()));
        assert!(p.brief.entry_side.is_some());
        assert!(
            sikkatu_model::validate(&p).is_empty(),
            "{:?}",
            sikkatu_model::validate(&p)
        );
        // Read again: the same model.
        let q = p.clone();
        apply_sketch(&mut p, &s, "inputs/sketch.dxf", b"bytes");
        assert_eq!(p, q);
    }

    /// The kinds of the objects of a DXF file whose handle (group 5, or 105 for a
    /// dimension style) is 0.
    fn zero_handles(bytes: &[u8]) -> Vec<String> {
        let text = String::from_utf8_lossy(bytes);
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        let mut kind = "";
        let mut out = Vec::new();
        for pair in lines.chunks(2) {
            if let [code, value] = pair {
                match *code {
                    "0" => kind = value,
                    "5" | "105" if *value == "0" => out.push(kind.to_string()),
                    _ => {}
                }
            }
        }
        out
    }

    #[test]
    fn sketch_add_then_read_round_trips() {
        let items = vec![
            Item {
                layer: "SKT_PLOT".into(),
                points: vec![
                    [0.0, 0.0],
                    [20000.0, 0.0],
                    [20000.0, 30000.0],
                    [0.0, 30000.0],
                ],
                text: None,
                kind: None,
            },
            Item {
                layer: "SKT_ROOM".into(),
                points: vec![
                    [2000.0, 2000.0],
                    [6000.0, 2000.0],
                    [6000.0, 6000.0],
                    [2000.0, 6000.0],
                ],
                text: None,
                kind: None,
            },
            Item {
                layer: "skt_label".into(),
                points: vec![[3000.0, 3000.0]],
                text: Some("Kitchen <b>".into()),
                kind: None,
            },
            Item {
                layer: "SKT_ENTRY".into(),
                points: vec![[10000.0, 0.0]],
                text: None,
                kind: None,
            },
            Item {
                layer: "SKT_NORTH".into(),
                points: vec![[0.0, 0.0], [1000.0, 1000.0]],
                text: None,
                kind: None,
            },
        ];
        for it in &items {
            assert_eq!(item_problem(it), None, "{it:?}");
        }
        let bytes = add(None, &items).unwrap();
        let s = read(&bytes).unwrap();
        assert_eq!(s.plots.len(), 1);
        assert_eq!(s.rooms[0].area_m2(), 16.0);
        assert_eq!(s.labels[0].text, "Kitchen b");
        assert_eq!(kind_of_label(&s.labels[0].text), Some(RoomKind::Kitchen));
        assert_eq!(entry_side(&s.plots[0], s.entries[0].at).1, Side::S);
        assert_eq!(north_angle_deg(&s.norths[0]), Some(-45.0));
        assert!(check(&s).is_empty(), "{:?}", check(&s));
        // A second add keeps the first objects; the same input gives the same bytes.
        let more = add(Some(&bytes), &items[1..3]).unwrap();
        assert_eq!(read(&more).unwrap().rooms.len(), 2);
        assert_eq!(add(None, &items).unwrap(), bytes);
        for (layer, n, problem) in [
            ("SKT_ROOF", 2, Some(("/layer", "arg-invalid"))),
            ("SKT_PLOT-2", 4, Some(("/layer", "arg-invalid"))),
            ("SKT_DOOR-2", 2, None),
            ("SKT_DOOR", 3, Some(("/points", "arg-invalid"))),
            ("skt_stair-3", 4, None),
        ] {
            let it = Item {
                layer: layer.into(),
                points: vec![[0.0, 0.0]; n],
                text: None,
                kind: None,
            };
            assert_eq!(item_problem(&it), problem, "{layer}");
        }
        let label = |kind: &str| Item {
            layer: "SKT_LABEL".into(),
            points: vec![[0.0, 0.0]],
            text: Some("Sala".into()),
            kind: Some(kind.into()),
        };
        assert_eq!(item_problem(&label("living")), None);
        assert_eq!(
            item_problem(&label("ballroom")),
            Some(("/kind", "arg-invalid"))
        );
    }

    /// A rectangle of `w` by `d` at `(x, y)`.
    fn rect(x: f64, y: f64, w: f64, d: f64) -> Vec<[f64; 2]> {
        vec![[x, y], [x + w, y], [x + w, y + d], [x, y + d]]
    }

    fn item(layer: &str, points: Vec<[f64; 2]>) -> Item {
        Item {
            layer: layer.into(),
            points,
            text: None,
            kind: None,
        }
    }

    #[test]
    fn storeys_doors_windows_stairs_and_kinds_are_read() {
        let mut items = vec![
            item("SKT_PLOT", rect(0.0, 0.0, 20000.0, 30000.0)),
            item("SKT_ROOM", rect(3000.0, 3000.0, 6000.0, 5000.0)),
            item("SKT_ROOM", rect(9000.0, 3000.0, 4000.0, 5000.0)),
            item("SKT_ROOM-2", rect(3000.0, 3000.0, 10000.0, 5000.0)),
            item("SKT_DOOR", vec![[5000.0, 3000.0], [6000.0, 3000.0]]),
            item("SKT_WINDOW-2", vec![[13000.0, 4000.0], [13000.0, 6000.0]]),
            item("SKT_WINDOW", vec![[5000.0, 12000.0], [6000.0, 12000.0]]),
            item("SKT_STAIR", rect(3000.0, 6000.0, 3000.0, 1000.0)),
        ];
        // A Spanish name with its kind in the XDATA; a Russian one by its word.
        items.push(Item {
            text: Some("Sala".into()),
            kind: Some("living".into()),
            ..item("SKT_LABEL", vec![[4000.0, 4000.0]])
        });
        items.push(Item {
            text: Some("\u{41a}\u{443}\u{445}\u{43d}\u{44f}".into()),
            ..item("SKT_LABEL", vec![[10000.0, 4000.0]])
        });
        items.push(Item {
            text: Some("Rec\u{e1}mara".into()),
            kind: Some("bedroom".into()),
            ..item("SKT_LABEL-2", vec![[4000.0, 4000.0]])
        });
        let bytes = add(None, &items).unwrap();
        // Every object written has a handle of its own: a reader of DXF (ezdxf, other
        // CAD programs) stops on a handle of 0, as the application SKT once had.
        assert_eq!(zero_handles(&bytes), Vec::<String>::new());
        let s = read(&bytes).unwrap();
        assert_eq!(s.storeys(), [1, 2]);
        assert_eq!(s.rooms[2].storey, 2);
        assert_eq!(room_kind(&s, 0), Some(RoomKind::Living));
        assert_eq!(room_kind(&s, 1), Some(RoomKind::Kitchen));
        // The label of the second storey names its room only.
        assert_eq!(room_kind(&s, 2), Some(RoomKind::Bedroom));
        assert_eq!(s.openings.len(), 3);
        assert!(s.openings[0].door && !s.openings[1].door);
        assert_eq!((s.openings[1].storey, s.openings[1].len()), (2, 2000.0));
        assert_eq!(s.stairs.len(), 1);
        // The window far from every wall is the one warning; the stair is drawn.
        let found: Vec<(&str, Vec<String>)> = check(&s)
            .iter()
            .map(|i| (i.code.as_str(), i.ids.clone()))
            .collect();
        assert_eq!(
            found,
            [(
                "sketch-opening-off-wall",
                vec![s.openings[2].handle.clone()]
            )]
        );
        // Without the stair the house has no way up.
        let no_stair: Vec<Item> = items
            .iter()
            .filter(|i| i.layer != "SKT_STAIR")
            .cloned()
            .collect();
        let s2 = read(&add(None, &no_stair).unwrap()).unwrap();
        assert!(check(&s2)
            .iter()
            .any(|i| i.code == Code::SketchStairMissing));
        // The brief: two storeys, the rooms on theirs, the house's area from the rooms.
        let mut p = Project::new(
            sikkatu_model::Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
            sikkatu_model::Title::parse("t").unwrap(),
            sikkatu_model::Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
        );
        apply_sketch(&mut p, &s, "inputs/sketch.dxf", &bytes);
        assert_eq!(p.brief.levels_count.as_ref().unwrap().value, 2);
        let levels: Vec<(RoomKind, ProgramLevel)> = p
            .brief
            .program
            .iter()
            .map(|r| (r.kind, r.level.clone()))
            .collect();
        assert!(levels.contains(&(RoomKind::Bedroom, ProgramLevel::Index(1))));
        assert!(levels.contains(&(RoomKind::Living, ProgramLevel::Index(0))));
        let sum: f64 = p
            .brief
            .program
            .iter()
            .filter(|r| matches!(r.area_m2.source, Source::Sketch { .. }))
            .map(|r| r.area_m2.value.target.0)
            .sum();
        assert_eq!(p.brief.total_area_m2.as_ref().unwrap().value.0, sum.round());
        // The readback keeps the storeys, the kinds and the openings.
        let back = read(&render(&s).unwrap()).unwrap();
        assert_eq!(back.storeys(), [1, 2]);
        assert_eq!(back.openings.len(), 3);
        assert_eq!(room_kind(&back, 0), Some(RoomKind::Living));
    }

    #[test]
    fn areas_are_inside_the_walls_and_their_band_is_the_tolerance() {
        // A living room of 6 by 5 m with a kitchen of 4 by 5 m east of it: the living
        // room loses half an outside wall (100 mm) on three sides and half a partition
        // (50 mm) on the fourth, the corners give back their squares.
        let items = vec![
            item("SKT_ROOM", rect(3000.0, 3000.0, 6000.0, 5000.0)),
            item("SKT_ROOM", rect(9000.0, 3000.0, 4000.0, 5000.0)),
        ];
        let s = read(&add(None, &items).unwrap()).unwrap();
        let kinds = [RoomKind::Living, RoomKind::Kitchen];
        let (min, target, max) = net_band(&s, 0, &kinds);
        assert_eq!(target, 28.1);
        // Every side 200 mm in, then out.
        assert_eq!((min, max), (23.9, 32.5));
        assert_eq!(net_band(&s, 1, &kinds).1, 18.5);
        // A carport has walls only toward the rooms it leans on.
        let open = [RoomKind::Living, RoomKind::Carport];
        assert_eq!(net_band(&s, 1, &open).1, 19.5);
    }

    #[test]
    fn sketch_render_draws_what_was_read() {
        let s = sketch("s01.dxf");
        let bytes = render(&s).unwrap();
        let back = read(&bytes).unwrap();
        assert_eq!(back.rooms.len(), s.rooms.len());
        assert_eq!(back.plots[0].pts, s.plots[0].pts);
        assert_eq!(graph(&back), graph(&s));
        assert_eq!(render(&s).unwrap(), bytes, "the same bytes every time");
    }

    /// A room without a caption is sketch-label-missing, a room with two
    /// sketch-label-many (the first by the file is taken), as SikkatuCAD says them.
    #[test]
    fn rooms_without_or_with_two_captions() {
        let item = |layer: &str, points: Vec<[f64; 2]>, text: Option<&str>| Item {
            layer: layer.into(),
            points,
            text: text.map(str::to_string),
            kind: None,
        };
        let square = |x: f64| {
            vec![
                [x, 2000.0],
                [x + 4000.0, 2000.0],
                [x + 4000.0, 6000.0],
                [x, 6000.0],
            ]
        };
        let items = vec![
            item(
                "SKT_PLOT",
                vec![
                    [0.0, 0.0],
                    [20000.0, 0.0],
                    [20000.0, 30000.0],
                    [0.0, 30000.0],
                ],
                None,
            ),
            item("SKT_ROOM", square(2000.0), None),
            item("SKT_ROOM", square(8000.0), None),
            item("SKT_LABEL", vec![[9000.0, 3000.0]], Some("Kitchen")),
            item("SKT_LABEL", vec![[10000.0, 5000.0]], Some("Storage")),
        ];
        let s = read(&add(None, &items).unwrap()).unwrap();
        let found = check(&s);
        let codes: Vec<&str> = found.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(
            codes,
            ["sketch-label-missing", "sketch-label-many"],
            "{found:?}"
        );
        assert_eq!(found[0].ids, [s.rooms[0].handle.clone()]);
        assert_eq!(found[1].ids.len(), 3);
        assert!(found[1].message.contains("Kitchen"), "{}", found[1].message);
        assert_eq!(room_kind(&s, 1), Some(RoomKind::Kitchen));
    }

    /// A caption names its kind in the languages of SikkatuCAD: Spanish of Mexico, and
    /// Chinese and Thai, whose words stand without spaces (escapes keep the sources
    /// English: "Rec\u{e1}mara principal", a master bedroom (south), bedroom 2, a stair
    /// room).
    #[test]
    fn captions_in_other_languages_name_kinds() {
        for (text, kind) in [
            ("Rec\u{e1}mara principal", Some(RoomKind::Bedroom)),
            (
                "\u{4e3b}\u{5367}\u{5ba4}\u{ff08}\u{5357}\u{ff09}",
                Some(RoomKind::Bedroom),
            ),
            (
                "\u{e2b}\u{e49}\u{e2d}\u{e07}\u{e19}\u{e2d}\u{e19} 2",
                Some(RoomKind::Bedroom),
            ),
            ("\u{697c}\u{68af}\u{95f4}", Some(RoomKind::Stair)),
            (
                "\u{e17}\u{e35}\u{e48}\u{e08}\u{e2d}\u{e14}\u{e23}\u{e16}",
                Some(RoomKind::Carport),
            ),
            ("\u{82b1}\u{56ed}", None),
        ] {
            assert_eq!(kind_of_label(text), kind, "{text}");
        }
    }

    #[test]
    fn sketch_labels_are_cleaned() {
        assert_eq!(clean_label("  a<b>{c}\u{7}\n d "), "a b c d");
        let long: String = "x".repeat(100);
        assert_eq!(
            clean_label(&long).chars().count(),
            sketch_data().label_max_chars
        );
    }
}
