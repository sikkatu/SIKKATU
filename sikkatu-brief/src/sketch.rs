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
    /// The sagitta of a piece of an arc, mm (PR 3.13).
    pub arc_mm: f64,
    /// Objects farther than this from the origin of the drawing are read from the corner
    /// of the plot (PR 3.13).
    pub far_mm: i64,
    /// The bounds of the usual larger side of a room, mm (PR 3.13).
    pub room_side_min_mm: i64,
    pub room_side_max_mm: i64,
    /// How many objects not read the text of a finding names (PR 3.13).
    pub unused_shown: usize,
    /// The units of an area below the name in a caption ("m2", "sq.m", ...), lower
    /// case, without spaces.
    pub area_units: Vec<String>,
}

/// The texts of the sketch (`data/texts_<lang>.json`, object `sketch`) in the language of
/// the call (PR 3.17).
pub fn sketch_texts() -> &'static SketchTexts {
    static T: sikkatu_model::lang::ByLang<SketchTexts> = sikkatu_model::lang::ByLang::new();
    sikkatu_model::lang::object(sikkatu_model::lang::TextFile::Texts, "sketch", &T)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchTexts {
    pub no_label: String,
    /// `{area}`.
    pub area: String,
    pub unknown: String,
    /// `{type}`, `{layer}`, `{handle}`: an object the reading does not take.
    pub unused: String,
    /// `{n}`: more of them.
    pub more: String,
    /// `{name}`, `{handle}`: a room by its caption.
    pub room: String,
    /// `{handle}`, `{area}`: a room without a caption.
    pub room_bare: String,
    /// `{handle}`: the plot, as in "the contour of the plot".
    pub plot: String,
    /// `{room}`: a room, as in "the contour of the room".
    pub room_of: String,
    /// `{handle}`: a stair.
    pub stair: String,
    /// `{w}`, `{h}`: the size of the plot.
    pub plot_side: String,
    /// `{side}`: the usual larger side of a room.
    pub room_side: String,
    /// `{side}`: the extent of the objects of the layers.
    pub extent: String,
    /// `{units}`: the units the sizes fit.
    pub suggest: String,
    /// `{room}`: a room named in `sketch.remove` or `sketch.replace`.
    pub target: String,
    /// `{room}`, `{storey}`: the same with its storey.
    pub target_storey: String,
    /// `{x}`, `{y}`: where the origin went, metres.
    pub origin: String,
    /// The names of the units of `$INSUNITS`.
    pub units: BTreeMap<String, String>,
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
    /// Where the coordinates are read from, millimetres of the drawing (PR 3.13): the
    /// origin of the drawing, or the corner of the plot when the drawing lies far from it.
    pub origin_mm: (i64, i64),
    /// The objects of the layers `SKT_*` the reading does not take (PR 3.13).
    pub unused: Vec<Unused>,
    /// The extent of the objects of the layers when it is beyond 10 km (wrong units):
    /// nothing else is read (PR 3.13).
    pub extent_mm: Option<i64>,
}

/// An object of a layer `SKT_*` the reading does not take: a type it does not read
/// there, a layer it does not know (PR 3.13).
#[derive(Clone, Debug, PartialEq)]
pub struct Unused {
    pub handle: String,
    pub layer: String,
    pub kind: String,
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

/// A whole millimetre of a coordinate read from `origin` (mm of the drawing); `None`
/// beyond the range of the geometry.
fn to_mm(v: f64, scale: f64, origin: i64) -> Option<i64> {
    round_mm(v * scale - origin as f64)
}

/// A whole millimetre; `None` beyond the range of the geometry.
fn round_mm(x: f64) -> Option<i64> {
    let x = x.round();
    (x.is_finite() && x.abs() <= sikkatu_geom::MAX_COORD_MM as f64).then_some(x as i64)
}

fn fill(template: &str, vars: &[(&str, String)]) -> String {
    let mut out = template.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

/// The distance between two points, mm.
fn dist(a: Pt, b: Pt) -> f64 {
    let (dx, dy) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
    (dx * dx + dy * dy).sqrt()
}

/// The inner points of the arc from `a` to `b` whose bulge is `bulge` (the tangent of a
/// quarter of its angle, positive anticlockwise), the arc halved until the sagitta of a
/// piece is at most `arc_mm` (PR 3.13). Square roots only: the half of an arc has the
/// bulge `b / (1 + sqrt(1 + b^2))`, and the middle of an arc stands off the middle of
/// its chord by the bulge times half the chord.
fn arc_points(
    a: (f64, f64),
    b: (f64, f64),
    bulge: f64,
    arc_mm: f64,
    depth: u8,
    out: &mut Vec<(f64, f64)>,
) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let chord = (dx * dx + dy * dy).sqrt();
    if depth == 0 || chord == 0.0 || (bulge * chord / 2.0).abs() <= arc_mm {
        return;
    }
    let mid = (
        (a.0 + b.0) / 2.0 + dy * bulge / 2.0,
        (a.1 + b.1) / 2.0 - dx * bulge / 2.0,
    );
    let half = bulge / (1.0 + (1.0 + bulge * bulge).sqrt());
    arc_points(a, mid, half, arc_mm, depth - 1, out);
    out.push(mid);
    arc_points(mid, b, half, arc_mm, depth - 1, out);
}

/// The name a caption gives: its first line and those after it that are not an area
/// ("12,5 m2" below the name, PR 3.13), cleaned.
pub fn caption_name(plain: &str) -> String {
    let units = &sketch_data().area_units;
    let is_area = |l: &str| {
        let t: String = l
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase();
        let end = t
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
            .unwrap_or(t.len());
        t.starts_with(|c: char| c.is_ascii_digit()) && units.iter().any(|u| *u == t[end..])
    };
    let lines: Vec<&str> = plain
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let kept: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(i, l)| *i == 0 || !is_area(l))
        .map(|(_, l)| *l)
        .collect();
    clean_label(&kept.join(" "))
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

/// A contour of a polyline, read from `origin`: its arcs followed (PR 3.13), and a last
/// point on the first one or nearer to it than `gap_mm` taken away, the contour closed
/// (PR 3.13: the click that closes a contour on its first point, or just beside it).
fn contour(pl: &LwPolyline, scale: f64, origin: (i64, i64), storey: u8) -> Option<Contour> {
    let d = sketch_data();
    let at = |v: &LwVertex| {
        (
            v.location.x * scale - origin.0 as f64,
            v.location.y * scale - origin.1 as f64,
        )
    };
    let n = pl.vertices.len();
    let mut raw: Vec<(f64, f64)> = Vec::new();
    for (i, v) in pl.vertices.iter().enumerate() {
        let a = at(v);
        raw.push(a);
        // The arc to the next vertex, to the first one when the polyline is closed.
        if v.bulge != 0.0 && (i + 1 < n || pl.is_closed) {
            let b = at(&pl.vertices[(i + 1) % n]);
            arc_points(a, b, v.bulge, d.arc_mm, 16, &mut raw);
        }
    }
    let mut pts: Vec<Pt> = Vec::new();
    for (x, y) in raw {
        let p = Pt::new(round_mm(x)?, round_mm(y)?);
        if pts.last() != Some(&p) {
            pts.push(p);
        }
    }
    let mut clicked = false;
    if pts.len() >= 2 && pts.first() == pts.last() {
        pts.pop();
        clicked = true;
    }
    while pts.len() > 3 && dist(pts[0], pts[pts.len() - 1]) <= d.gap_mm as f64 {
        pts.pop();
        clicked = true;
    }
    let gap_mm = if pl.is_closed || clicked || pts.len() < 2 {
        0
    } else {
        dist(pts[0], pts[pts.len() - 1]).round() as i64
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

/// Reads the layers `SKT_*` of a DXF file. A file that does not read as DXF is an error;
/// everything else is a finding of [`check`], units that do not fit and a drawing far
/// from its origin among them (PR 3.13).
pub fn read(bytes: &[u8]) -> Result<Sketch, SketchError> {
    from_doc(&parse(bytes)?)
}

/// The document of a DXF file; a broken file must not take the program down with it.
fn parse(bytes: &[u8]) -> Result<CadDocument, SketchError> {
    let data = bytes.to_vec();
    std::panic::catch_unwind(move || {
        DxfReader::from_reader(std::io::Cursor::new(data)).and_then(|r| r.read())
    })
    .map_err(|_| SketchError("the DXF reader failed on this file".into()))?
    .map_err(|e| SketchError(e.to_string().chars().take(200).collect()))
}

/// Whether a layer belongs to the sketch by its name (`SKT_...`), known or not.
fn sketch_layer(name: &str) -> bool {
    name.trim().to_ascii_uppercase().starts_with("SKT_")
}

/// Where the coordinates of a sketch are read from (PR 3.13).
enum Frame {
    /// From this point, mm of the drawing.
    At((i64, i64)),
    /// The objects of the layers spread over more than the geometry holds (mm): wrong
    /// units.
    Wide(i64),
}

/// The frame of the objects of the layers the reading knows: the origin of the drawing;
/// the corner of the plot (else of all of them) floored to a whole metre when they lie
/// farther than `far_mm` from it with a small extent (UTM coordinates, metres from a far
/// point); an extent beyond the geometry is wrong units (PR 3.13).
fn frame_of(doc: &CadDocument, scale: f64) -> Frame {
    let mut all: Vec<(f64, f64)> = Vec::new();
    let mut plot: Vec<(f64, f64)> = Vec::new();
    for e in doc.model_space_entities() {
        let Some((layer, _)) = split_layer(&e.common().layer) else {
            continue;
        };
        let pts: Vec<(f64, f64)> = match e {
            EntityType::LwPolyline(pl) => pl
                .vertices
                .iter()
                .map(|v| (v.location.x, v.location.y))
                .collect(),
            EntityType::Text(t) => vec![(t.insertion_point.x, t.insertion_point.y)],
            EntityType::MText(t) => vec![(t.insertion_point.x, t.insertion_point.y)],
            EntityType::Point(p) => vec![(p.location.x, p.location.y)],
            EntityType::Line(l) => vec![(l.start.x, l.start.y), (l.end.x, l.end.y)],
            _ => Vec::new(),
        };
        let pts: Vec<(f64, f64)> = pts
            .into_iter()
            .map(|(x, y)| (x * scale, y * scale))
            .filter(|p| p.0.is_finite() && p.1.is_finite())
            .collect();
        if layer == "SKT_PLOT" && plot.is_empty() {
            plot.clone_from(&pts);
        }
        all.extend(pts);
    }
    let bounds = |v: &[(f64, f64)]| {
        v.iter().fold(
            (
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
            ),
            |b, p| (b.0.min(p.0), b.1.max(p.0), b.2.min(p.1), b.3.max(p.1)),
        )
    };
    if all.is_empty() {
        return Frame::At((0, 0));
    }
    let (x0, x1, y0, y1) = bounds(&all);
    let extent = (x1 - x0).max(y1 - y0);
    if extent > sikkatu_geom::MAX_COORD_MM as f64 {
        return Frame::Wide(extent.round() as i64);
    }
    let far = x0.abs().max(x1.abs()).max(y0.abs()).max(y1.abs());
    if far <= sketch_data().far_mm as f64 {
        return Frame::At((0, 0));
    }
    let (cx, cy) = if plot.is_empty() {
        (x0, y0)
    } else {
        let b = bounds(&plot);
        (b.0, b.2)
    };
    let metre = |v: f64| (v / 1000.0).floor() as i64 * 1000;
    Frame::At((metre(cx), metre(cy)))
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
    match frame_of(doc, scale) {
        Frame::Wide(extent) => {
            s.extent_mm = Some(extent);
            return Ok(s);
        }
        Frame::At(origin) => s.origin_mm = origin,
    }
    let origin = s.origin_mm;
    for e in doc.model_space_entities() {
        let handle = handle_text(e.common().handle);
        let unused = |e: &EntityType| Unused {
            handle: handle.clone(),
            layer: e.common().layer.clone(),
            kind: e.as_entity().entity_type().to_string(),
        };
        let Some((layer, storey)) = split_layer(&e.common().layer) else {
            if sketch_layer(&e.common().layer) {
                s.unused.push(unused(e));
            }
            continue;
        };
        let pt = |x: f64, y: f64| -> Result<Pt, SketchError> {
            Ok(Pt::new(
                to_mm(x, scale, origin.0).ok_or_else(|| far(&handle))?,
                to_mm(y, scale, origin.1).ok_or_else(|| far(&handle))?,
            ))
        };
        match (layer, e) {
            ("SKT_PLOT", EntityType::LwPolyline(pl)) => {
                s.plots
                    .push(contour(pl, scale, origin, 1).ok_or_else(|| far(&handle))?);
            }
            ("SKT_ROOM", EntityType::LwPolyline(pl)) => {
                s.rooms
                    .push(contour(pl, scale, origin, storey).ok_or_else(|| far(&handle))?);
            }
            ("SKT_STAIR", EntityType::LwPolyline(pl)) => {
                s.stairs
                    .push(contour(pl, scale, origin, storey).ok_or_else(|| far(&handle))?);
            }
            ("SKT_LABEL", EntityType::Text(t)) => {
                let at = pt(t.insertion_point.x, t.insertion_point.y)?;
                // A TEXT keeps a character beyond its code page as \U+XXXX (PR 3.13).
                let plain = decode_escapes(&t.value);
                s.labels.push(Label {
                    handle,
                    storey,
                    text: caption_name(&plain),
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
                    text: caption_name(&plain),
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
                let (ox, oy) = (origin.0 as f64, origin.1 as f64);
                s.norths.push(Arrow {
                    handle,
                    from: (l.start.x * scale - ox, l.start.y * scale - oy),
                    to: (l.end.x * scale - ox, l.end.y * scale - oy),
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
            _ => s.unused.push(unused(e)),
        }
    }
    Ok(s)
}

/// A room in the text of a finding: its caption and handle, or its handle and area
/// when it has none (PR 3.13).
pub fn room_ref(s: &Sketch, c: &Contour) -> String {
    let t = sketch_texts();
    match label_of(s, c) {
        Some(l) => fill(
            &t.room,
            &[
                ("name", s.labels[l].text.clone()),
                ("handle", c.handle.clone()),
            ],
        ),
        None => fill(
            &t.room_bare,
            &[
                ("handle", c.handle.clone()),
                (
                    "area",
                    sikkatu_model::input::num(round_to(c.area_m2(), 10.0)),
                ),
            ],
        ),
    }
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
/// `sketch-self-intersect`) stop its reading, and units that do not fit the sizes (the
/// extent of the objects, the plot, the usual room; with the units that would fit) are
/// the only finding (in wrong units every measure is wrong); warnings
/// (`sketch-origin-moved`, `sketch-plot-many`, `sketch-plot-missing`,
/// `sketch-entity-unused`, `sketch-room-outside-plot`, `sketch-room-overlap` on one
/// storey, `sketch-label-unknown`, `sketch-label-missing`, `sketch-label-many`,
/// `sketch-opening-off-wall`, `sketch-stair-missing`) go with the facts. A finding names
/// a room by its caption (PR 3.13).
pub fn check(s: &Sketch) -> Vec<Issue> {
    let d = sketch_data();
    let t = sketch_texts();
    let mut out = Vec::new();
    // The units: the extent of the objects, the size of the plot, the usual size of a
    // room (PR 3.13). In wrong units every other measure is wrong too: this one is enough.
    let units = |side: f64, lo: f64, hi: f64, detail: String, ids: Vec<String>| {
        let found = [INSUNITS_MM, 6, 5, 1, 2].into_iter().find(|&u| {
            let k = scale_of(u) / s.scale;
            (k - 1.0).abs() > 1e-9 && (lo..=hi).contains(&(side * k))
        });
        let name = |u: i16| {
            t.units
                .get(&u.to_string())
                .cloned()
                .unwrap_or_else(|| u.to_string())
        };
        let suggest = found.map_or(String::new(), |u| fill(&t.suggest, &[("units", name(u))]));
        let mut i = Issue::new(
            Code::SketchUnitsSuspect,
            ids,
            &[
                ("detail", detail),
                ("units", name(s.insunits)),
                ("suggest", suggest),
            ],
        )
        .with_data("insunits", json!(s.insunits));
        if let Some(u) = found {
            i = i.with_data("suggest_insunits", json!(u));
        }
        i
    };
    if let Some(extent) = s.extent_mm {
        out.push(units(
            extent as f64,
            d.plot_min_mm as f64,
            d.plot_max_mm as f64,
            fill(&t.extent, &[("side", extent.to_string())]),
            Vec::new(),
        ));
        return out;
    }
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
                out.push(units(
                    side as f64,
                    d.plot_min_mm as f64,
                    d.plot_max_mm as f64,
                    fill(&t.plot_side, &[("w", w.to_string()), ("h", h.to_string())]),
                    ids(&[&plot.handle]),
                ));
                return out;
            }
        }
    }
    let mut sides: Vec<i64> = s
        .rooms
        .iter()
        .filter(|r| r.pts.len() >= 3)
        .map(|r| {
            let (xs, ys) = (r.pts.iter().map(|p| p.x), r.pts.iter().map(|p| p.y));
            let w = xs.clone().max().unwrap_or(0) - xs.min().unwrap_or(0);
            let h = ys.clone().max().unwrap_or(0) - ys.min().unwrap_or(0);
            w.max(h)
        })
        .collect();
    sides.sort_unstable();
    if let Some(&side) = sides.get(sides.len() / 2) {
        if side < d.room_side_min_mm || side > d.room_side_max_mm {
            out.push(units(
                side as f64,
                d.room_side_min_mm as f64,
                d.room_side_max_mm as f64,
                fill(&t.room_side, &[("side", side.to_string())]),
                Vec::new(),
            ));
            return out;
        }
    }
    // Far from the origin of the drawing: read from the corner of the plot (PR 3.13).
    if s.origin_mm != (0, 0) {
        let m = |v: i64| (v / 1000).to_string();
        out.push(
            Issue::new(
                Code::SketchOriginMoved,
                Vec::new(),
                &[(
                    "detail",
                    fill(
                        &t.origin,
                        &[("x", m(s.origin_mm.0)), ("y", m(s.origin_mm.1))],
                    ),
                )],
            )
            .with_data("origin_mm", json!([s.origin_mm.0, s.origin_mm.1])),
        );
    }
    // One plot (the codes of SikkatuCAD, PR 3.13).
    if s.plots.len() > 1 {
        let handles: Vec<&str> = s.plots.iter().map(|p| p.handle.as_str()).collect();
        out.push(Issue::new(Code::SketchPlotMany, ids(&handles), &[]));
    }
    if s.plots.is_empty() {
        out.push(Issue::new(Code::SketchPlotMissing, Vec::new(), &[]));
    }
    // What the reading does not take (PR 3.13).
    if !s.unused.is_empty() {
        let detail: Vec<String> = s
            .unused
            .iter()
            .take(d.unused_shown)
            .map(|u| {
                fill(
                    &t.unused,
                    &[
                        ("type", u.kind.clone()),
                        ("layer", u.layer.clone()),
                        ("handle", u.handle.clone()),
                    ],
                )
            })
            .collect();
        let more = s.unused.len().saturating_sub(d.unused_shown);
        let mut text = detail.join(sikkatu_model::lang::list_sep());
        if more > 0 {
            text.push_str(&fill(&t.more, &[("n", more.to_string())]));
        }
        let handles: Vec<&str> = s.unused.iter().map(|u| u.handle.as_str()).collect();
        let items: Vec<Value> = s
            .unused
            .iter()
            .map(|u| json!({"handle": u.handle, "layer": u.layer, "type": u.kind}))
            .collect();
        out.push(
            Issue::new(Code::SketchEntityUnused, ids(&handles), &[("detail", text)])
                .with_data("items", json!(items)),
        );
    }
    let room_ref = |c: &Contour| room_ref(s, c);
    let what = |c: &Contour, k: usize| match k {
        0 => fill(&t.plot, &[("handle", c.handle.clone())]),
        1 => fill(&t.room_of, &[("room", room_ref(c))]),
        _ => fill(&t.stair, &[("handle", c.handle.clone())]),
    };
    let contours = s
        .plots
        .iter()
        .take(1)
        .map(|c| (c, 0))
        .chain(s.rooms.iter().map(|c| (c, 1)))
        .chain(s.stairs.iter().map(|c| (c, 2)));
    for (c, k) in contours {
        if !c.closed() {
            out.push(
                Issue::new(
                    Code::SketchOpenContour,
                    ids(&[&c.handle]),
                    &[
                        (
                            "detail",
                            format!("{} {}", c.gap_mm, sikkatu_model::lang::unit("mm")),
                        ),
                        ("what", what(c, k)),
                    ],
                )
                .with_data("gap_mm", json!(c.gap_mm)),
            );
        } else if c.poly().self_intersects() {
            out.push(Issue::new(
                Code::SketchSelfIntersect,
                ids(&[&c.handle]),
                &[("what", what(c, k))],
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
                    Issue::new(
                        Code::SketchRoomOutsidePlot,
                        ids(&[&r.handle]),
                        &[("room", room_ref(r))],
                    )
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
                    Issue::new(
                        Code::SketchRoomOverlap,
                        ids(&[&a.handle, &b.handle]),
                        &[("room", room_ref(a)), ("other", room_ref(b))],
                    )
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
            [] => out.push(Issue::new(
                Code::SketchLabelMissing,
                ids(&[&r.handle]),
                &[("room", room_ref(r))],
            )),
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
                        &[
                            ("detail", s.labels[many[0]].text.clone()),
                            ("room", room_ref(r)),
                        ],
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
                &sikkatu_model::catalog::sketch_plan_texts().door
            } else {
                &sikkatu_model::catalog::sketch_plan_texts().window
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
    let was = p.site.boundary.as_ref().map(|b| b.value.clone());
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
    crate::plot::keep_place(p, was.as_deref());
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
    let lang = p
        .brief
        .lang
        .or_else(|| (!names.is_empty()).then(|| Lang::of(&names)));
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

/// The text of a TEXT with the letters beyond the code page of its drawing, written as
/// `\U+XXXX` or, in the older multibyte pages, `\M+nXXXX`.
fn decode_escapes(text: &str) -> String {
    use acadrust::io::dxf::code_page::{decode_cif_escapes, decode_mif_escapes};
    decode_cif_escapes(&decode_mif_escapes(text))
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
        Some(bytes) => parse(bytes)?,
        None => new_doc(),
    };
    let origin = origin_of(&doc);
    draw(&mut doc, items, origin)?;
    write(&doc)
}

/// The frame a document is read in, mm of the drawing (PR 3.13): points far from the
/// origin of the drawing go back where they are drawn.
fn origin_of(doc: &CadDocument) -> (f64, f64) {
    match frame_of(doc, scale_of(doc.header.insertion_units)) {
        Frame::At(o) => (o.0 as f64, o.1 as f64),
        Frame::Wide(_) => (0.0, 0.0),
    }
}

/// Draws `items` (millimetres of the frame `origin`) into the units of `doc`.
fn draw(doc: &mut CadDocument, items: &[Item], origin: (f64, f64)) -> Result<(), SketchError> {
    let per = scale_of(doc.header.insertion_units);
    for name in [
        "SKT_PLOT",
        "SKT_ROOM",
        "SKT_LABEL",
        "SKT_ENTRY",
        "SKT_NORTH",
    ] {
        ensure_layer(doc, name, color_of(name));
    }
    let height = sketch_data().text_mm / per;
    for it in items {
        let (base, storey) =
            split_layer(&it.layer).ok_or_else(|| SketchError(format!("layer {}", it.layer)))?;
        let name = layer_name(base, storey);
        ensure_layer(doc, &name, color_of(base));
        let pts: Vec<(f64, f64)> = it
            .points
            .iter()
            .map(|p| ((p[0] + origin.0) / per, (p[1] + origin.1) / per))
            .collect();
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
                    Some(k) => with_kind(doc, t, k),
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
    Ok(())
}

/// What `sketch.remove` and `sketch.replace` take away (PR 3.13): an object of a layer
/// `SKT_*` by its handle, or a room by its name as `sketch.read` reports it (and its
/// storey when two storeys have it). A room goes with the labels inside it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Target {
    /// The handle of the object (`rooms[].handle` of `sketch.read`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    /// The name of a room (`rooms[].name` of `sketch.read`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<String>,
    /// The storey of the room, as in `rooms[].storey`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storey: Option<u8>,
}

/// What is wrong with a target: the JSON pointer below it and the reason.
pub fn target_problem(t: &Target) -> Option<(&'static str, &'static str)> {
    match (&t.handle, &t.room) {
        (None, None) => Some(("/handle", "arg-missing")),
        (Some(_), Some(_)) => Some(("/room", "arg-unknown")),
        (Some(_), None) if t.storey.is_some() => Some(("/storey", "arg-unknown")),
        (Some(h), None)
            if h.is_empty() || h.len() > 16 || !h.chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            Some(("/handle", "arg-invalid"))
        }
        (None, Some(r)) if r.trim().is_empty() => Some(("/room", "arg-missing")),
        (None, Some(r)) if r.chars().count() > 200 => Some(("/room", "arg-too-long")),
        _ => None,
    }
}

/// Why objects cannot be taken away (PR 3.13).
#[derive(Clone, Debug, PartialEq)]
pub enum RemoveError {
    /// No object of the layers `SKT_*` has that handle, no room has that name.
    Unknown(String),
    /// More rooms than one have that name: their handles.
    Many(String, Vec<String>),
    File(SketchError),
}

impl From<SketchError> for RemoveError {
    fn from(e: SketchError) -> RemoveError {
        RemoveError::File(e)
    }
}

/// How a target is named in a reason: the handle, or the name and the storey.
pub fn target_text(t: &Target) -> String {
    let texts = sketch_texts();
    match (&t.handle, &t.room, t.storey) {
        (Some(h), _, _) => h.clone(),
        (None, Some(r), Some(k)) => fill(
            &texts.target_storey,
            &[("room", r.trim().to_string()), ("storey", k.to_string())],
        ),
        (None, Some(r), None) => fill(&texts.target, &[("room", r.trim().to_string())]),
        _ => String::new(),
    }
}

fn same_name(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    !a.trim().is_empty() && norm(a) == norm(b)
}

/// The handles `targets` take away from the sketch `s` read from `doc`, in the order of
/// the file: a room with its labels.
fn targets_of(
    doc: &CadDocument,
    s: &Sketch,
    targets: &[Target],
) -> Result<Vec<String>, RemoveError> {
    let names = room_names(s);
    let mut out: Vec<String> = Vec::new();
    for t in targets {
        let rooms: Vec<usize> = match (&t.handle, &t.room) {
            (Some(h), _) => {
                let h = h.to_ascii_uppercase();
                let on_layer = doc.entities().any(|e| {
                    handle_text(e.common().handle) == h && sketch_layer(&e.common().layer)
                });
                if !on_layer {
                    return Err(RemoveError::Unknown(target_text(t)));
                }
                out.push(h.clone());
                s.rooms
                    .iter()
                    .position(|r| r.handle == h)
                    .into_iter()
                    .collect()
            }
            (None, Some(name)) => {
                let found: Vec<usize> = (0..s.rooms.len())
                    .filter(|&i| same_name(&names[i], name))
                    .filter(|&i| t.storey.is_none_or(|k| s.rooms[i].storey == k))
                    .collect();
                match found.len() {
                    0 => return Err(RemoveError::Unknown(target_text(t))),
                    1 => {}
                    _ => {
                        let handles = found.iter().map(|&i| s.rooms[i].handle.clone()).collect();
                        return Err(RemoveError::Many(target_text(t), handles));
                    }
                }
                out.push(s.rooms[found[0]].handle.clone());
                found
            }
            _ => return Err(RemoveError::Unknown(String::new())),
        };
        for i in rooms {
            let (room, poly) = (&s.rooms[i], s.rooms[i].poly());
            out.extend(
                s.labels
                    .iter()
                    .filter(|l| l.storey == room.storey && poly.contains(l.at))
                    .map(|l| l.handle.clone()),
            );
        }
    }
    let order: Vec<String> = doc
        .entities()
        .map(|e| handle_text(e.common().handle))
        .collect();
    out.sort_by_key(|h| order.iter().position(|o| o == h));
    out.dedup();
    Ok(out)
}

/// Takes the handles away; the other objects keep their order and their handles.
fn take_away(doc: &mut CadDocument, handles: &[String]) {
    let gone: Vec<acadrust::Handle> = doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| handles.contains(&handle_text(*h)))
        .collect();
    for h in &gone {
        doc.remove_entity(*h);
    }
    for br in doc.block_records.iter_mut() {
        br.entity_handles.retain(|h| !gone.contains(h));
    }
}

/// The sketch `base` without `targets` (PR 3.13) and the handles taken away.
pub fn remove(base: &[u8], targets: &[Target]) -> Result<(Vec<u8>, Vec<String>), RemoveError> {
    let mut doc = parse(base)?;
    let s = from_doc(&doc)?;
    let gone = targets_of(&doc, &s, targets)?;
    take_away(&mut doc, &gone);
    Ok((write(&doc)?, gone))
}

/// The sketch `base` with `target` taken away and `items` drawn in its place, in the
/// frame the sketch was read in before (PR 3.13); the handles taken away.
pub fn replace(
    base: &[u8],
    target: &Target,
    items: &[Item],
) -> Result<(Vec<u8>, Vec<String>), RemoveError> {
    let mut doc = parse(base)?;
    let s = from_doc(&doc)?;
    let origin = origin_of(&doc);
    let gone = targets_of(&doc, &s, std::slice::from_ref(target))?;
    take_away(&mut doc, &gone);
    draw(&mut doc, items, origin)?;
    Ok((write(&doc)?, gone))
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
            .unwrap_or_else(|| sketch_texts().unknown.clone());
        let name = if names[i].is_empty() {
            sketch_texts().no_label.clone()
        } else {
            names[i].clone()
        };
        let area = sketch_texts()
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
    // Drawn where the sketch is drawn, when it was read from the corner of its plot
    // (PR 3.13).
    if s.origin_mm != (0, 0) {
        let by = Vector3::new(s.origin_mm.0 as f64, s.origin_mm.1 as f64, 0.0);
        for e in doc.entities_mut() {
            e.as_entity_mut().translate(by);
        }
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
            ("s07.dxf", vec![]),
            ("s08.dxf", vec!["sketch-entity-unused"]),
            ("s09.dxf", vec!["sketch-units-suspect"]),
            ("s10.dxf", vec!["sketch-origin-moved"]),
        ];
        for (name, want) in cases {
            let s = sketch(name);
            assert_eq!(codes(&s), want, "{name}: {:?}", check(&s));
        }
        // The findings name the rooms by their captions (PR 3.13).
        let kitchen = "\u{ab}\u{41a}\u{443}\u{445}\u{43d}\u{44f}\u{bb} (33)";
        for name in ["s03.dxf", "s04.dxf"] {
            let found = check(&sketch(name));
            assert!(
                found[0].message.contains(kitchen),
                "{name}: {}",
                found[0].message
            );
        }
    }

    /// The sketches of PR 3.13: s07 drawn by hand (a kitchen closed by a click near its
    /// first point, a bay of the living room as an arc, a caption in the escapes of an old
    /// code page, the area of a bedroom on the second line of its caption) reads as s01
    /// with the bay; s08 lists what it does not take and reads as s01; s09, drawn in
    /// metres in a drawing of millimetres, is told to be in metres; s10, in metres of
    /// UTM, is read from the corner of its plot and is s01 there.
    #[test]
    fn the_sketches_of_the_revision_read_as_drawn() {
        let s01 = sketch("s01.dxf");
        let text = fs::read_to_string(dir().join("s01.graph.json")).unwrap();
        let want: Value = serde_json::from_str(&text).unwrap();
        let want: Vec<[String; 2]> = serde_json::from_value(want["pairs"].clone()).unwrap();

        let s = sketch("s07.dxf");
        assert_eq!(graph(&s), want);
        assert_eq!(room_names(&s), room_names(&s01));
        assert_eq!(s.rooms[1].pts, s01.rooms[1].pts);
        // The bay: a segment of a circle of chord 6 m and sagitta 600 mm holds 2.42 m2;
        // read in pieces of a sagitta of 20 mm at most, 2.38 (by its chord alone, none).
        let bay = s.rooms[0].area_m2() - s01.rooms[0].area_m2();
        assert!((bay - 2.42).abs() < 0.05, "{bay}");

        let s = sketch("s08.dxf");
        assert_eq!(graph(&s), want);
        let kinds: Vec<(&str, &str)> = s
            .unused
            .iter()
            .map(|u| (u.kind.as_str(), u.layer.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                ("CIRCLE", "SKT_ROOM"),
                ("LINE", "SKT_PLOT"),
                ("TEXT", "SKT_TREE")
            ]
        );

        let found = check(&sketch("s09.dxf"));
        assert_eq!(found[0].data.as_ref().unwrap()["suggest_insunits"], 6);
        assert!(
            found[0].message.contains("\u{43c}\u{435}\u{442}\u{440}"),
            "{}",
            found[0].message
        );

        let s = sketch("s10.dxf");
        assert_eq!(s.origin_mm, (412_345_000, 6_012_345_000));
        assert_eq!(graph(&s), want);
        let shifted: Vec<Pt> = s01.rooms[0]
            .pts
            .iter()
            .map(|p| Pt::new(p.x + 600, p.y + 600))
            .collect();
        assert_eq!(s.rooms[0].pts, shifted);
        let areas = |s: &Sketch| s.rooms.iter().map(Contour::area_m2).collect::<Vec<_>>();
        assert_eq!(areas(&s), areas(&s01));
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

    /// A DXF of `entities` in the units `insunits`, read back (PR 3.13).
    fn doc_of(insunits: i16, entities: Vec<EntityType>) -> Sketch {
        let mut doc = new_doc();
        doc.header.insertion_units = insunits;
        for e in entities {
            if let Some((base, storey)) = split_layer(&e.common().layer) {
                ensure_layer(&mut doc, &layer_name(base, storey), color_of(base));
            }
            doc.add_entity(e).unwrap();
        }
        read(&write(&doc).unwrap()).unwrap()
    }

    fn open(pts: &[(f64, f64)], layer: &str) -> EntityType {
        let mut e = polyline(pts, layer);
        if let EntityType::LwPolyline(pl) = &mut e {
            pl.is_closed = false;
        }
        e
    }

    fn plot() -> EntityType {
        polyline(
            &[
                (0.0, 0.0),
                (20000.0, 0.0),
                (20000.0, 30000.0),
                (0.0, 30000.0),
            ],
            "SKT_PLOT",
        )
    }

    /// The last point of a contour on its first one, or nearer to it than 50 mm, closes
    /// the contour and is taken away; a wider gap stays an open contour (PR 3.13).
    #[test]
    fn a_click_on_or_near_the_first_point_closes_a_contour() {
        let sq = |x: f64| {
            vec![
                (x, 2000.0),
                (x + 4000.0, 2000.0),
                (x + 4000.0, 6000.0),
                (x, 6000.0),
            ]
        };
        let with = |x: f64, last: (f64, f64)| {
            let mut v = sq(x);
            v.push(last);
            v
        };
        let s = doc_of(
            INSUNITS_MM,
            vec![
                plot(),
                open(&with(1000.0, (1000.0, 2000.0)), "SKT_ROOM"),
                polyline(&with(6000.0, (6030.0, 2020.0)), "SKT_ROOM"),
                open(&with(11000.0, (11000.0, 2040.0)), "SKT_ROOM"),
                open(&with(1000.0, (1000.0, 2200.0)), "SKT_ROOM-2"),
            ],
        );
        for r in &s.rooms[..3] {
            assert_eq!((r.pts.len(), r.gap_mm), (4, 0), "{r:?}");
            assert!(r.good(), "{r:?}");
        }
        assert_eq!(s.rooms[3].pts.len(), 5);
        assert_eq!(s.rooms[3].gap_mm, 200);
        let found = check(&s);
        let open: Vec<&Issue> = found
            .iter()
            .filter(|i| i.code == Code::SketchOpenContour)
            .collect();
        assert_eq!(open.len(), 1, "{found:?}");
        assert_eq!(open[0].ids, [s.rooms[3].handle.clone()]);
    }

    /// A side drawn as an arc is read along the arc: a room of 4 x 4 m with a half circle
    /// of 2 m over its top side holds 16 m2 and half of a circle, not 16 m2 (PR 3.13).
    #[test]
    fn arcs_are_read_along_the_arc() {
        let mut pl = LwPolyline::new();
        for (x, y, b) in [
            (2000.0, 2000.0, 0.0),
            (6000.0, 2000.0, 0.0),
            (6000.0, 6000.0, 1.0),
            (2000.0, 6000.0, 0.0),
        ] {
            let mut v = LwVertex::from_coords(x, y);
            v.bulge = b;
            pl.vertices.push(v);
        }
        pl.is_closed = true;
        pl.common.layer = "SKT_ROOM".into();
        let s = doc_of(INSUNITS_MM, vec![plot(), EntityType::LwPolyline(pl)]);
        let want = 16.0 + std::f64::consts::PI * 2.0;
        let got = s.rooms[0].area_m2();
        assert!((got - want).abs() / want < 0.01, "{got} {want}");
        // Every piece of the arc keeps within 20 mm of it: the top lies near y = 8000.
        let top = s.rooms[0].pts.iter().map(|p| p.y).max().unwrap();
        assert!((7980..=8000).contains(&top), "{top}");
        assert!(s.rooms[0].good());
    }

    /// Objects of the layers SKT the reading does not take are named: a LINE where a
    /// room is a closed polyline, a CIRCLE on the plot, a layer it does not know and a
    /// storey beyond 9; a layer of another name is no part of the sketch (PR 3.13).
    #[test]
    fn objects_the_reading_does_not_take_are_named() {
        let mut circle = acadrust::entities::Circle::new();
        circle.common.layer = "SKT_PLOT".into();
        let mut stray = Point::from_coords(100.0, 100.0, 0.0);
        stray.common.layer = "SKT_ROOMS".into();
        let s = doc_of(
            INSUNITS_MM,
            vec![
                plot(),
                polyline(
                    &[
                        (1000.0, 1000.0),
                        (5000.0, 1000.0),
                        (5000.0, 5000.0),
                        (1000.0, 5000.0),
                    ],
                    "SKT_ROOM",
                ),
                text("Kitchen", 2000.0, 2000.0, 250.0, "SKT_LABEL"),
                line((1000.0, 9000.0), (5000.0, 9000.0), "SKT_ROOM"),
                EntityType::Circle(circle),
                EntityType::Point(stray),
                text("x", 3000.0, 3000.0, 250.0, "SKT_LABEL-12"),
                line((0.0, 0.0), (1.0, 1.0), "0"),
            ],
        );
        let kinds: Vec<(&str, &str)> = s
            .unused
            .iter()
            .map(|u| (u.kind.as_str(), u.layer.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                ("LINE", "SKT_ROOM"),
                ("CIRCLE", "SKT_PLOT"),
                ("POINT", "SKT_ROOMS"),
                ("TEXT", "SKT_LABEL-12")
            ]
        );
        let found = check(&s);
        let un: Vec<&Issue> = found
            .iter()
            .filter(|i| i.code == Code::SketchEntityUnused)
            .collect();
        assert_eq!(un.len(), 1, "{found:?}");
        assert_eq!(un[0].ids.len(), 4);
        assert!(un[0].message.contains("CIRCLE"), "{}", un[0].message);
        assert_eq!(un[0].data.as_ref().unwrap()["items"][0]["type"], "LINE");
    }

    /// A TEXT keeps letters beyond its code page as \U+XXXX; an area below the name of a
    /// room is no part of the name (PR 3.13).
    #[test]
    fn captions_decode_escapes_and_drop_their_area_line() {
        let s = doc_of(
            INSUNITS_MM,
            vec![
                plot(),
                polyline(
                    &[
                        (1000.0, 1000.0),
                        (5000.0, 1000.0),
                        (5000.0, 5000.0),
                        (1000.0, 5000.0),
                    ],
                    "SKT_ROOM",
                ),
                text(
                    "\\U+041A\\U+0443\\U+0445\\U+043D\\U+044F",
                    2000.0,
                    2000.0,
                    250.0,
                    "SKT_LABEL",
                ),
            ],
        );
        assert_eq!(s.labels[0].text, "\u{41a}\u{443}\u{445}\u{43d}\u{44f}");
        assert_eq!(room_kind(&s, 0), Some(RoomKind::Kitchen));
        let bedroom = "\u{421}\u{43f}\u{430}\u{43b}\u{44c}\u{43d}\u{44f}";
        for (text, name) in [
            (
                format!("{bedroom}\n14,2 \u{43c}\u{b2}"),
                bedroom.to_string(),
            ),
            (format!("{bedroom}\n14.2m2"), bedroom.to_string()),
            (format!("{bedroom}\n2"), format!("{bedroom} 2")),
            ("12 m2".to_string(), "12 m2".to_string()),
        ] {
            assert_eq!(caption_name(&text), name, "{text}");
        }
    }

    /// Units that do not fit the sizes are named with the units that do: millimetres in
    /// a drawing that says metres, by the extent of the objects or by its rooms (PR 3.13).
    #[test]
    fn units_that_do_not_fit_are_named_with_the_units_that_do() {
        let room = |x: f64| {
            polyline(
                &[
                    (x, 0.0),
                    (x + 3000.0, 0.0),
                    (x + 3000.0, 3000.0),
                    (x, 3000.0),
                ],
                "SKT_ROOM",
            )
        };
        // The plot of 20 x 30 "metres": 30 km.
        let s = doc_of(6, vec![plot(), room(1000.0)]);
        let found = check(&s);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, Code::SketchUnitsSuspect);
        assert_eq!(found[0].data.as_ref().unwrap()["suggest_insunits"], 4);
        // Rooms of 3000 "metres" without a plot.
        let s = doc_of(6, vec![room(0.0)]);
        let found = check(&s);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, Code::SketchUnitsSuspect);
        assert_eq!(found[0].data.as_ref().unwrap()["suggest_insunits"], 4);
        assert!(
            found[0]
                .message
                .contains("\u{43c}\u{435}\u{442}\u{440}\u{44b}"),
            "{}",
            found[0].message
        );
    }

    /// A sketch drawn in metres of UTM is read from the corner of its plot floored to a
    /// whole metre, with a finding that says so; what is added to it goes where it is
    /// drawn, and the readback lies where the sketch does (PR 3.13).
    #[test]
    fn a_sketch_far_from_the_origin_is_read_from_the_corner_of_its_plot() {
        let (e, n) = (650_123.4, 1_512_345.6);
        let at = |x: f64, y: f64| (e + x, n + y);
        let s = doc_of(
            6,
            vec![
                polyline(
                    &[at(0.0, 0.0), at(20.0, 0.0), at(20.0, 30.0), at(0.0, 30.0)],
                    "SKT_PLOT",
                ),
                polyline(
                    &[at(2.0, 2.0), at(6.0, 2.0), at(6.0, 6.0), at(2.0, 6.0)],
                    "SKT_ROOM",
                ),
                text("Kitchen", e + 3.0, n + 3.0, 0.25, "SKT_LABEL"),
            ],
        );
        assert_eq!(s.origin_mm, (650_123_000, 1_512_345_000));
        assert_eq!(s.plots[0].pts[0], Pt::new(400, 600));
        assert_eq!(s.rooms[0].pts[0], Pt::new(2400, 2600));
        let found = check(&s);
        let codes: Vec<&str> = found.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(codes, ["sketch-origin-moved"], "{found:?}");
        assert_eq!(
            found[0].data.as_ref().unwrap()["origin_mm"],
            json!([650_123_000_i64, 1_512_345_000_i64])
        );
        // A room added in the frame of the reading lands beside the first one.
        let mut doc = new_doc();
        doc.header.insertion_units = 6;
        for e in [
            polyline(
                &[at(0.0, 0.0), at(20.0, 0.0), at(20.0, 30.0), at(0.0, 30.0)],
                "SKT_PLOT",
            ),
            polyline(
                &[at(2.0, 2.0), at(6.0, 2.0), at(6.0, 6.0), at(2.0, 6.0)],
                "SKT_ROOM",
            ),
        ] {
            ensure_layer(&mut doc, &e.common().layer.clone(), 7);
            doc.add_entity(e).unwrap();
        }
        let base = write(&doc).unwrap();
        let more = add(
            Some(&base),
            &[item("SKT_ROOM", rect(6400.0, 2600.0, 3000.0, 4000.0))],
        )
        .unwrap();
        let t = read(&more).unwrap();
        assert_eq!(t.origin_mm, s.origin_mm);
        assert_eq!(t.rooms[1].pts[0], Pt::new(6400, 2600));
        // The readback lies where the sketch does, in millimetres.
        let back = read(&render(&s).unwrap()).unwrap();
        assert_eq!(back.origin_mm, (650_123_000, 1_512_345_000));
        assert_eq!(back.rooms[0].pts[0], Pt::new(2400, 2600));
    }

    /// One plot: more than one, or none, is said with the codes of SikkatuCAD; a finding
    /// names a room by its caption (PR 3.13).
    #[test]
    fn plots_and_rooms_are_named_in_findings() {
        let room = polyline(
            &[
                (1000.0, 1000.0),
                (5000.0, 1000.0),
                (5000.0, 5000.0),
                (1000.0, 5000.0),
            ],
            "SKT_ROOM",
        );
        let s = doc_of(INSUNITS_MM, vec![plot(), plot(), room.clone()]);
        let codes: Vec<String> = check(&s)
            .iter()
            .map(|i| i.code.as_str().to_string())
            .collect();
        assert!(codes.contains(&"sketch-plot-many".to_string()), "{codes:?}");
        let s = doc_of(
            INSUNITS_MM,
            vec![
                open(
                    &[
                        (1000.0, 1000.0),
                        (5000.0, 1000.0),
                        (5000.0, 5000.0),
                        (1000.0, 5000.0),
                    ],
                    "SKT_ROOM",
                ),
                text("Kitchen", 2000.0, 2000.0, 250.0, "SKT_LABEL"),
            ],
        );
        let found = check(&s);
        let codes: Vec<&str> = found.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(
            codes,
            ["sketch-plot-missing", "sketch-open-contour"],
            "{found:?}"
        );
        assert!(
            found[1].message.contains("\u{ab}Kitchen\u{bb}"),
            "{}",
            found[1].message
        );
    }

    /// A room goes with the labels inside it and the other objects keep their order and
    /// handles; an object of another layer is not the sketch's to take; what is drawn in
    /// place of a room of a far sketch goes into the frame it was read in (PR 3.13).
    #[test]
    fn remove_takes_a_room_with_its_labels_and_replace_keeps_the_frame() {
        let mut doc = new_doc();
        let room = |x: f64, layer: &str| {
            polyline(
                &[
                    (x, 1000.0),
                    (x + 4000.0, 1000.0),
                    (x + 4000.0, 5000.0),
                    (x, 5000.0),
                ],
                layer,
            )
        };
        let entities = vec![
            plot(),
            room(1000.0, "SKT_ROOM"),
            text("Kitchen", 2000.0, 2000.0, 250.0, "SKT_LABEL"),
            text("12 m2", 2000.0, 3000.0, 250.0, "SKT_LABEL"),
            room(5000.0, "SKT_ROOM"),
            text("Bedroom", 6000.0, 2000.0, 250.0, "SKT_LABEL"),
            room(1000.0, "SKT_ROOM-2"),
            text("Kitchen", 2000.0, 2000.0, 250.0, "SKT_LABEL-2"),
            line((0.0, 0.0), (100.0, 100.0), "0"),
        ];
        for e in entities {
            if let Some((base, storey)) = split_layer(&e.common().layer) {
                ensure_layer(&mut doc, &layer_name(base, storey), color_of(base));
            }
            doc.add_entity(e).unwrap();
        }
        let base = write(&doc).unwrap();
        let s = read(&base).unwrap();
        let other = doc
            .entities()
            .last()
            .map(|e| handle_text(e.common().handle))
            .unwrap();
        let by_room = |name: &str, storey: Option<u8>| Target {
            handle: None,
            room: Some(name.into()),
            storey,
        };
        let by_handle = |h: &str| Target {
            handle: Some(h.into()),
            room: None,
            storey: None,
        };
        assert_eq!(
            remove(&base, &[by_room("kitchen", None)]).unwrap_err(),
            RemoveError::Many(
                "\u{ab}kitchen\u{bb}".into(),
                vec![s.rooms[0].handle.clone(), s.rooms[2].handle.clone()]
            )
        );
        assert_eq!(
            remove(&base, &[by_handle(&other)]).unwrap_err(),
            RemoveError::Unknown(other.clone())
        );
        let (bytes, gone) = remove(&base, &[by_room("Kitchen", Some(1))]).unwrap();
        assert_eq!(
            gone,
            [
                s.rooms[0].handle.clone(),
                s.labels[0].handle.clone(),
                s.labels[1].handle.clone()
            ]
        );
        let t = read(&bytes).unwrap();
        assert_eq!(t.rooms, s.rooms[1..].to_vec());
        assert_eq!(t.labels, s.labels[2..].to_vec());
        assert_eq!(parse(&bytes).unwrap().entities().count(), 6);

        // A far sketch: the room drawn in place of the bedroom lands where it is meant to.
        let (e, n) = (650_123_400.0, 1_512_345_600.0);
        let mut far = new_doc();
        for x in [plot(), room(1000.0, "SKT_ROOM"), room(5000.0, "SKT_ROOM")] {
            let mut x = x;
            x.as_entity_mut().translate(Vector3::new(e, n, 0.0));
            ensure_layer(&mut far, &x.common().layer.clone(), 7);
            far.add_entity(x).unwrap();
        }
        let base = write(&far).unwrap();
        let s = read(&base).unwrap();
        assert_eq!(s.origin_mm, (650_123_000, 1_512_345_000));
        assert_eq!(s.rooms[1].pts[0], Pt::new(5400, 1600));
        let wider = item("SKT_ROOM", rect(5400.0, 1600.0, 5000.0, 4000.0));
        let (bytes, gone) = replace(
            &base,
            &by_handle(&s.rooms[1].handle.to_lowercase()),
            &[wider],
        )
        .unwrap();
        assert_eq!(gone, [s.rooms[1].handle.clone()]);
        let t = read(&bytes).unwrap();
        assert_eq!(t.origin_mm, s.origin_mm);
        assert_eq!(t.rooms[1].pts[0], Pt::new(5400, 1600));
        assert_eq!(t.rooms[1].area_m2(), 20.0);
    }
}
