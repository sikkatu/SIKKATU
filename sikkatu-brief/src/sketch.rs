// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sketch: a DXF drawing on the layers `SKT_*` becomes facts of `site` and `brief`
//! with their source `{kind: sketch, file, handle}`, read by Rust without a language
//! model. The plot (`SKT_PLOT`, one closed LWPOLYLINE) becomes `site.boundary`; the
//! rooms (`SKT_ROOM`, closed LWPOLYLINEs) with their names (`SKT_LABEL`, TEXT or MTEXT
//! inside the contour) become rooms of the program, their areas the targets; rooms
//! whose borders run side by side become neighbours (`prefer`); the side of the plot
//! nearest to `SKT_ENTRY` (a POINT or a short LINE) is the side of the entry;
//! `SKT_NORTH` (a LINE towards north) gives `site.north_angle_deg`. Units come from
//! `$INSUNITS`; without it the drawing is read in millimetres and the size of the plot
//! is checked (`sketch-units-suspect`). The thresholds are in `data/sketch.json`.
//!
//! Doors, windows, stairs and the storeys of the layer suffix `-2` come with the plan
//! from the sketch (PR 3.7); here those layers are not read.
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
use acadrust::tables::Layer;
use acadrust::types::{Color, DxfVersion, Vector3};
use acadrust::{CadDocument, DxfReader, DxfWriter};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_geom::{difference, intersection, Poly, Pt};
use sikkatu_model::{
    sha256_hex, Adjacency, AdjacencyRule, AreaRange, Code, Deg, Fact, InputFile, Issue,
    ProgramLevel, ProgramRoom, Project, Real, RoomKind, Side, Source, SpcId, Xy,
};

use crate::apply::{changed, defaults_of, fit_site, name_rooms, next, to_value, Applied, Lang};
use crate::data::{defaults, kind_key, room_of_word};

/// The layers this reading knows.
pub const LAYERS: [&str; 5] = [
    "SKT_PLOT",
    "SKT_ROOM",
    "SKT_LABEL",
    "SKT_ENTRY",
    "SKT_NORTH",
];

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

/// A contour of the sketch: its DXF handle, its vertices in millimetres, and the gap
/// between its ends when the polyline is not closed (0 when it is).
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub handle: String,
    pub pts: Vec<Pt>,
    pub gap_mm: i64,
}

impl Contour {
    fn poly(&self) -> Poly {
        Poly::new(self.pts.clone())
    }

    /// Area, m².
    pub fn area_m2(&self) -> f64 {
        self.poly().area() as f64 / 1e6
    }

    fn closed(&self) -> bool {
        self.gap_mm <= sketch_data().gap_mm && self.pts.len() >= 3
    }
}

/// A text of `SKT_LABEL`.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub handle: String,
    pub text: String,
    pub at: Pt,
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

fn layer_is(layer: &str, name: &str) -> bool {
    layer.eq_ignore_ascii_case(name)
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

fn contour(pl: &LwPolyline, scale: f64) -> Option<Contour> {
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
        pts,
        gap_mm,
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
        let layer = e.common().layer.as_str();
        let handle = handle_text(e.common().handle);
        match e {
            EntityType::LwPolyline(pl) if layer_is(layer, "SKT_PLOT") => {
                s.plots
                    .push(contour(pl, scale).ok_or_else(|| far(&handle))?);
            }
            EntityType::LwPolyline(pl) if layer_is(layer, "SKT_ROOM") => {
                s.rooms
                    .push(contour(pl, scale).ok_or_else(|| far(&handle))?);
            }
            EntityType::Text(t) if layer_is(layer, "SKT_LABEL") => {
                let at = Pt::new(
                    to_mm(t.insertion_point.x, scale).ok_or_else(|| far(&handle))?,
                    to_mm(t.insertion_point.y, scale).ok_or_else(|| far(&handle))?,
                );
                s.labels.push(Label {
                    handle,
                    text: clean_label(&t.value),
                    at,
                });
            }
            EntityType::MText(t) if layer_is(layer, "SKT_LABEL") => {
                let at = Pt::new(
                    to_mm(t.insertion_point.x, scale).ok_or_else(|| far(&handle))?,
                    to_mm(t.insertion_point.y, scale).ok_or_else(|| far(&handle))?,
                );
                let plain = parse_mtext(&t.value, true).to_plain_text();
                s.labels.push(Label {
                    handle,
                    text: clean_label(&plain),
                    at,
                });
            }
            EntityType::Point(p) if layer_is(layer, "SKT_ENTRY") => {
                let at = Pt::new(
                    to_mm(p.location.x, scale).ok_or_else(|| far(&handle))?,
                    to_mm(p.location.y, scale).ok_or_else(|| far(&handle))?,
                );
                s.entries.push(Mark { handle, at });
            }
            EntityType::Line(l) if layer_is(layer, "SKT_ENTRY") => {
                let mx = (l.start.x + l.end.x) / 2.0;
                let my = (l.start.y + l.end.y) / 2.0;
                let at = Pt::new(
                    to_mm(mx, scale).ok_or_else(|| far(&handle))?,
                    to_mm(my, scale).ok_or_else(|| far(&handle))?,
                );
                s.entries.push(Mark { handle, at });
            }
            EntityType::Line(l) if layer_is(layer, "SKT_NORTH") => {
                s.norths.push(Arrow {
                    handle,
                    from: (l.start.x * scale, l.start.y * scale),
                    to: (l.end.x * scale, l.end.y * scale),
                });
            }
            _ => {}
        }
    }
    Ok(s)
}

/// The room of each label: the first label (in the order of the file) whose point lies
/// inside the contour.
fn label_of(s: &Sketch, room: &Contour) -> Option<usize> {
    let poly = room.poly();
    s.labels.iter().position(|l| poly.contains(l.at))
}

/// The kind a label names, by the words of `data/room_names.json`: the first word of
/// the label the table knows.
pub fn kind_of_label(text: &str) -> Option<RoomKind> {
    text.split_whitespace()
        .find_map(|w| room_of_word(w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-')))
        .map(|(k, _)| k)
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// The findings of a sketch: errors (`sketch-units-suspect`, `sketch-open-contour`,
/// `sketch-self-intersect`) stop its reading, and a plot of a suspect size is the only
/// finding (in wrong units every measure is wrong); warnings (`sketch-room-outside-plot`,
/// `sketch-room-overlap`, `sketch-label-unknown`) go with the facts.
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
    let contours = s.plots.iter().take(1).chain(s.rooms.iter());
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
    let good = |c: &Contour| c.closed() && !c.poly().self_intersects();
    let plot = s.plots.first().filter(|c| good(c));
    let rooms: Vec<&Contour> = s.rooms.iter().filter(|c| good(c)).collect();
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
        for b in &rooms[i + 1..] {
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
    for r in &rooms {
        match label_of(s, r) {
            Some(l) if kind_of_label(&s.labels[l].text).is_some() => {}
            Some(l) => out.push(Issue::new(
                Code::SketchLabelUnknown,
                ids(&[&r.handle, &s.labels[l].handle]),
                &[("detail", s.labels[l].text.clone())],
            )),
            None => out.push(Issue::new(
                Code::SketchLabelUnknown,
                ids(&[&r.handle]),
                &[("detail", d.texts.no_label.clone())],
            )),
        }
    }
    out
}

fn round_to(x: f64, per: f64) -> f64 {
    (x * per).round() / per
}

/// The length of the border of `a` that runs within `near_mm` of the border of `b`,
/// side against parallel side, millimetres.
fn shared_mm(a: &Contour, b: &Contour) -> f64 {
    let d = sketch_data();
    let sin_tol = libm::sin(d.parallel_deg.to_radians());
    let sides = |c: &Contour| -> Vec<((f64, f64), (f64, f64))> {
        let n = c.pts.len();
        (0..n)
            .map(|i| {
                let (p, q) = (c.pts[i], c.pts[(i + 1) % n]);
                ((p.x as f64, p.y as f64), (q.x as f64, q.y as f64))
            })
            .collect()
    };
    let mut total = 0.0;
    for (p, q) in sides(a) {
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len == 0.0 {
            continue;
        }
        let (ux, uy) = (dx / len, dy / len);
        let mut covered: Vec<(f64, f64)> = Vec::new();
        for (r, s) in sides(b) {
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
        // The union of the covered parts of this side.
        covered.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut end = f64::NEG_INFINITY;
        for (lo, hi) in covered {
            let from = lo.max(end);
            if hi > from {
                total += hi - from;
            }
            end = end.max(hi);
        }
    }
    total
}

/// The neighbours among the rooms (indices into `s.rooms`, `i < j`): the border of
/// either runs within `near_mm` of the other on at least `shared_mm`.
pub fn neighbours(s: &Sketch) -> Vec<(usize, usize)> {
    let d = sketch_data();
    let mut out = Vec::new();
    for i in 0..s.rooms.len() {
        for j in i + 1..s.rooms.len() {
            let (a, b) = (&s.rooms[i], &s.rooms[j]);
            if a.pts.len() < 3 || b.pts.len() < 3 {
                continue;
            }
            if shared_mm(a, b).max(shared_mm(b, a)) >= d.shared_mm {
                out.push((i, j));
            }
        }
    }
    out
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
    kind: RoomKind,
    name: String,
    area_m2: f64,
}

/// Writes the facts of a sketch without errors into the model: the plot, the north,
/// the side of the entry and the rooms; `meta.sketch` names the file and the hash of
/// its `bytes`. The rooms of a kind the
/// sketch has replace the rooms of that kind (their ids kept in order, as a reply that
/// names a kind does, `apply`); rooms that an earlier sketch gave and this one does not
/// go; rooms of the user's words of other kinds stay.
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
    let rooms: Vec<SketchRoom> = s
        .rooms
        .iter()
        .map(|r| {
            let label = label_of(s, r).map(|l| s.labels[l].text.clone());
            let kind = label
                .as_deref()
                .and_then(kind_of_label)
                .unwrap_or(RoomKind::Other);
            SketchRoom {
                handle: r.handle.clone(),
                kind,
                name: label.unwrap_or_default(),
                area_m2: r.area_m2(),
            }
        })
        .collect();
    let mut kinds: Vec<RoomKind> = Vec::new();
    for r in &rooms {
        if !kinds.contains(&r.kind) {
            kinds.push(r.kind);
        }
    }
    let from_sketch = |r: &ProgramRoom| matches!(r.area_m2.source, Source::Sketch { .. });
    p.brief
        .program
        .retain(|r| !(from_sketch(r) && !kinds.contains(&r.kind)));
    let band = defaults().area_band;
    let mut id_of: Vec<Option<SpcId>> = vec![None; rooms.len()];
    for k in &kinds {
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
                    .filter(|a| !matches!(a.source, Source::Sketch { .. }))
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
            let a = tenth(r.area_m2);
            p.brief.program.push(ProgramRoom {
                id: id.clone(),
                kind: r.kind,
                name: r.name.clone(),
                level: ProgramLevel::Index(0),
                area_m2: Fact::new(
                    AreaRange {
                        min: Real(tenth(a * band.min)),
                        target: Real(a),
                        max: Real(tenth(a * band.max)),
                    },
                    source(file, &r.handle),
                ),
                min_width_mm: None,
                adjacent: keep.get(&id).cloned().unwrap_or_default(),
                daylight: None,
                glazing: None,
                ensuite_of: None,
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

/// What `sketch.read` tells about the rooms: name, kind, area, where in the plot, the
/// neighbours by name.
pub fn rooms_report(s: &Sketch) -> Value {
    let names = room_names(s);
    let pairs = neighbours(s);
    let plot = s.plots.first();
    let rows: Vec<Value> = s
        .rooms
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let kind = kind_of_label(&names[i]).map(kind_key);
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
                "name": names[i],
                "kind": kind,
                "area_m2": tenth(r.area_m2()),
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

fn write(doc: &CadDocument) -> Result<Vec<u8>, SketchError> {
    DxfWriter::new(doc)
        .write_to_vec()
        .map_err(|e| SketchError(e.to_string()))
}

/// One object `sketch.add` draws: its layer, its points in millimetres of the frame of
/// the sketch, the text of a label.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// `SKT_PLOT` or `SKT_ROOM` (a closed contour, 3 points or more), `SKT_LABEL` (one
    /// point and `text`), `SKT_ENTRY` (one point), `SKT_NORTH` (two points, towards north).
    pub layer: String,
    pub points: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// What is wrong with an item: the JSON pointer below the item and the reason.
pub fn item_problem(it: &Item) -> Option<(&'static str, &'static str)> {
    let layer = LAYERS.iter().find(|l| layer_is(&it.layer, l));
    let Some(layer) = layer else {
        return Some(("/layer", "arg-invalid"));
    };
    let n = it.points.len();
    let ok = match *layer {
        "SKT_PLOT" | "SKT_ROOM" => (3..=1000).contains(&n),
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
    match (*layer, &it.text) {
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
    for (name, color) in [
        ("SKT_PLOT", 3),
        ("SKT_ROOM", 5),
        ("SKT_LABEL", 7),
        ("SKT_ENTRY", 1),
        ("SKT_NORTH", 2),
    ] {
        ensure_layer(&mut doc, name, color);
    }
    let height = sketch_data().text_mm / per;
    for it in items {
        let layer = LAYERS
            .iter()
            .find(|l| layer_is(&it.layer, l))
            .copied()
            .ok_or_else(|| SketchError(format!("layer {}", it.layer)))?;
        let pts: Vec<(f64, f64)> = it.points.iter().map(|p| (p[0] / per, p[1] / per)).collect();
        let e = match layer {
            "SKT_PLOT" | "SKT_ROOM" => polyline(&pts, layer),
            "SKT_LABEL" => text(
                &clean_label(it.text.as_deref().unwrap_or_default()),
                pts[0].0,
                pts[0].1,
                height,
                layer,
            ),
            "SKT_ENTRY" => {
                let mut pt = Point::new();
                pt.location = Vector3::new(pts[0].0, pts[0].1, 0.0);
                pt.common.layer = layer.to_string();
                EntityType::Point(pt)
            }
            _ => line(pts[0], pts[1], layer),
        };
        doc.add_entity(e).map_err(|e| SketchError(e.to_string()))?;
    }
    write(&doc)
}

/// The sketch drawn back as it was read, for the user to compare in SikkatuCAD: the
/// plot and the rooms on their layers, each room with its name, kind and area
/// (`READ_AREA`), lines between the centres of neighbours (`READ_NEAR`), the entry (with
/// a cross on `READ_ENTRY`: a point alone is hard to see) and the north. Millimetres,
/// `$INSUNITS` 4.
pub fn render(s: &Sketch) -> Result<Vec<u8>, SketchError> {
    let d = sketch_data();
    let mut doc = new_doc();
    for (name, color) in [
        ("SKT_PLOT", 3),
        ("SKT_ROOM", 5),
        ("SKT_LABEL", 7),
        ("SKT_ENTRY", 1),
        ("SKT_NORTH", 2),
        ("READ_AREA", 4),
        ("READ_NEAR", 6),
        ("READ_ENTRY", 1),
    ] {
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
        doc.add_entity(e)
            .map(|_| ())
            .map_err(|e| SketchError(e.to_string()))
    };
    if let Some(plot) = s.plots.first() {
        let pts: Vec<(f64, f64)> = plot.pts.iter().map(f).collect();
        add(&mut doc, polyline(&pts, "SKT_PLOT"))?;
    }
    let names = room_names(s);
    for (i, r) in s.rooms.iter().enumerate() {
        let pts: Vec<(f64, f64)> = r.pts.iter().map(f).collect();
        add(&mut doc, polyline(&pts, "SKT_ROOM"))?;
        let (cx, cy) = centre(r);
        let kind = kind_of_label(&names[i])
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
            .replace("{area}", &crate::summary::num(r.area_m2()));
        add(
            &mut doc,
            centred(&name, cx, cy + d.text_mm * 0.75, d.text_mm, "SKT_LABEL"),
        )?;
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
            },
            Item {
                layer: "skt_label".into(),
                points: vec![[3000.0, 3000.0]],
                text: Some("Kitchen <b>".into()),
            },
            Item {
                layer: "SKT_ENTRY".into(),
                points: vec![[10000.0, 0.0]],
                text: None,
            },
            Item {
                layer: "SKT_NORTH".into(),
                points: vec![[0.0, 0.0], [1000.0, 1000.0]],
                text: None,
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
        let bad = Item {
            layer: "SKT_DOOR".into(),
            points: vec![[0.0, 0.0], [1.0, 0.0]],
            text: None,
        };
        assert_eq!(item_problem(&bad), Some(("/layer", "arg-invalid")));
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
