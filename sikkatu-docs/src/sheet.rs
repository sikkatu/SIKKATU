// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sheet of the variants of a plan (PR 3.12; until then `cargo xtask plan-sheet`):
//! one DXF in millimetres, a column per variant, its storeys one under another, each with
//! its axes, walls, doors with their swing, windows, stair, columns of the light frame,
//! rooms with their names and areas, the roof over the top storey; above each column the
//! explanation of the variant, under it a line for the owner's mark. `plan.generate` and
//! `plan.from_sketch` write it next to `candidates.json` as `variants.dxf`, so the user
//! opens the variants in SikkatuCAD; the plan of a sketch has the sketch over each storey
//! in red dashes and the list of its changes under the column. The words are those of
//! `data/plan_texts_ru.json`, object `sheet`.
//!
//! What a storey looks like is said once, by [`storey`], to whatever holds the [`Pen`]: this
//! sheet, or the picture of a storey for a screen ([`crate::picture`], PR 6.9).

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI};

use acadrust::document::CadDocument;
use acadrust::entities::{
    Arc, BoundaryEdge, BoundaryPath, Circle, EntityType, Hatch, Line, LwPolyline, LwVertex, MText,
    PolylineEdge, Text,
};
use acadrust::tables::{Layer, LineType, LineTypeElement, TextStyle};
use acadrust::types::{Color, DxfVersion, Vector2, Vector3};
use serde_json::Value;
use sikkatu_model::frame::{frame_rules, light_frame};
use sikkatu_model::{
    catalog, facade, Arch, GridAxis, Jamb, Level, StairHand, StairKind, StairStart, WallType,
};

/// The words of the sheet.
pub(crate) fn words() -> &'static BTreeMap<String, String> {
    static W: sikkatu_model::lang::ByLang<BTreeMap<String, String>> =
        sikkatu_model::lang::ByLang::new();
    sikkatu_model::lang::object(sikkatu_model::lang::TextFile::Plan, "sheet", &W)
}

/// `template` with `{key}` replaced by the values.
pub(crate) fn fill(template: &str, vars: &[(&str, String)]) -> String {
    let mut s = template.to_string();
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// `$INSUNITS` of millimetres.
const INSUNITS_MM: i16 = 4;
const TEXT_STYLE: &str = "SKT";
const LT_AXIS: &str = "SKT_DASHDOT";
const LT_ROOF: &str = "SKT_DASHED";
/// The gap between two variants and between two storeys, mm.
const GAP: f64 = 4000.0;
const STOREY_GAP: f64 = 2500.0;
/// The height of the letters of an explanation.
const EXPLAIN_H: f64 = 220.0;
/// How far the axes run past the outline, and the radius of their marks.
const AXIS_OUT: f64 = 1200.0;
const AXIS_MARK: f64 = 350.0;
/// The part of an axis that bends to a mark moved aside.
const AXIS_BEND: f64 = 350.0;
/// The mark of a column of the light frame.
const COLUMN: f64 = 200.0;

/// The mark of a riser, half as wide, and the half of the side of an octagon as wide as that.
const RISER: f64 = 150.0;
const RISER_SIDE: f64 = 0.414;

/// The colour of the waste pipes one buys.
const ORANGE: Color = Color::Index(30);

const LAYERS: [(&str, Color, &str); 11] = [
    ("SKETCH", Color::RED, LT_ROOF),
    ("AXIS", Color::MAGENTA, LT_AXIS),
    ("WALL", Color::WHITE, ""),
    ("WINDOW", Color::CYAN, ""),
    ("DOOR", Color::YELLOW, ""),
    ("STAIR", Color::GREEN, ""),
    ("COL", Color::RED, ""),
    ("ROOF", Color::BLUE, LT_ROOF),
    ("DRAIN", ORANGE, ""),
    ("ROOM", Color::WHITE, ""),
    ("TITLE", Color::WHITE, ""),
];

/// What a storey is drawn with: the points in the millimetres of the drawing, the layers those
/// of [`LAYERS`] (PR 6.9).
pub(crate) trait Pen {
    fn line(&mut self, a: [f64; 2], b: [f64; 2], layer: &str);
    fn polyline(&mut self, pts: &[[f64; 2]], closed: bool, layer: &str);
    /// A figure filled all over.
    fn solid(&mut self, pts: &[[f64; 2]], layer: &str);
    /// A circle in a full line, whatever the lines of its layer.
    fn circle(&mut self, at: [f64; 2], r: f64, layer: &str);
    /// A counterclockwise arc from the direction `from` to `to` (unit vectors along the axes).
    fn arc(&mut self, c: [f64; 2], r: f64, from: [f64; 2], to: [f64; 2], layer: &str);
    /// Lines of text one under another, the middle of them at `at`.
    fn label(&mut self, lines: &[String], at: [f64; 2], height: f64, layer: &str);
    /// The height of the letters of a room's name, mm: the usual one and the least.
    fn letters(&self) -> [f64; 2] {
        [ROOM_LABEL_HEIGHT, ROOM_LABEL_MIN]
    }
    /// What is drawn from here on belongs to the element `id`, or to none.
    fn element(&mut self, _id: Option<&str>) {}
}

struct Sheet {
    doc: CadDocument,
}

impl Sheet {
    fn new() -> Result<Sheet, String> {
        let mut doc = CadDocument::with_version(DxfVersion::AC1027);
        doc.header.insertion_units = INSUNITS_MM;
        for (name, pattern) in [
            (LT_AXIS, [600.0, -150.0, 0.0, -150.0].as_slice()),
            (LT_ROOF, [300.0, -150.0].as_slice()),
        ] {
            let mut lt = LineType::new(name);
            for &len in pattern {
                lt.add_element(if len < 0.0 {
                    LineTypeElement::space(len)
                } else {
                    LineTypeElement::dash(len)
                });
            }
            lt.pattern_length = pattern.iter().map(|l| l.abs()).sum();
            // A record of a table needs its own handle: a reader of DXF stops on a
            // handle of 0 or on two records with the same one.
            lt.handle = doc.allocate_handle();
            doc.line_types.add(lt).map_err(|e| e.to_string())?;
        }
        // Tahoma has Latin, Cyrillic and Thai (the style of the sheets of SikkatuCAD).
        let mut style = TextStyle::new(TEXT_STYLE);
        style.font_file = "tahoma.ttf".to_string();
        style.true_type_font = "Tahoma".to_string();
        style.handle = doc.allocate_handle();
        doc.text_styles.add(style).map_err(|e| e.to_string())?;
        for (name, color, lt) in LAYERS {
            let mut layer = Layer::new(name);
            layer.color = color;
            if !lt.is_empty() {
                layer.line_type = lt.to_string();
            }
            layer.handle = doc.allocate_handle();
            doc.layers.add(layer).map_err(|e| e.to_string())?;
        }
        Ok(Sheet { doc })
    }

    fn add(&mut self, mut e: EntityType, layer: &str) {
        e.common_mut().layer = layer.to_string();
        // Entities of the model space only fail on a handle clash, which a new document
        // does not have.
        let _ = self.doc.add_entity(e);
    }

    fn text(&mut self, value: &str, at: [f64; 2], height: f64, layer: &str) {
        let mut t = Text::with_value(value, Vector3::new(at[0], at[1], 0.0)).with_height(height);
        t.style = TEXT_STYLE.to_string();
        self.add(EntityType::Text(t), layer);
    }
}

impl Pen for Sheet {
    fn line(&mut self, a: [f64; 2], b: [f64; 2], layer: &str) {
        self.add(
            EntityType::Line(Line::from_coords(a[0], a[1], 0.0, b[0], b[1], 0.0)),
            layer,
        );
    }

    fn polyline(&mut self, pts: &[[f64; 2]], closed: bool, layer: &str) {
        let mut pl = LwPolyline::new();
        for p in pts {
            pl.vertices.push(LwVertex::from_coords(p[0], p[1]));
        }
        pl.is_closed = closed;
        self.add(EntityType::LwPolyline(pl), layer);
    }

    fn solid(&mut self, pts: &[[f64; 2]], layer: &str) {
        let mut h = Hatch::solid();
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            pts.iter().map(|p| Vector2::new(p[0], p[1])).collect(),
            true,
        )));
        h.add_path(path);
        self.add(EntityType::Hatch(Box::new(h)), layer);
        self.polyline(pts, true, layer);
    }

    fn circle(&mut self, at: [f64; 2], r: f64, layer: &str) {
        let mut e = EntityType::Circle(Circle::from_center_radius(
            Vector3::new(at[0], at[1], 0.0),
            r,
        ));
        e.common_mut().linetype = "Continuous".to_string();
        self.add(e, layer);
    }

    fn arc(&mut self, c: [f64; 2], r: f64, from: [f64; 2], to: [f64; 2], layer: &str) {
        let angle = |d: [f64; 2]| -> f64 {
            match (d[0] > 0.5, d[0] < -0.5, d[1] > 0.5) {
                (true, _, _) => 0.0,
                (_, _, true) => FRAC_PI_2,
                (_, true, _) => PI,
                _ => 3.0 * FRAC_PI_2,
            }
        };
        self.add(
            EntityType::Arc(Arc::from_center_radius_angles(
                Vector3::new(c[0], c[1], 0.0),
                r,
                angle(from),
                angle(to),
            )),
            layer,
        );
    }

    /// The lines do not wrap by themselves (a width of 0; the default of 10 would break a
    /// label at its spaces).
    fn label(&mut self, lines: &[String], at: [f64; 2], height: f64, layer: &str) {
        let mut m = MText::with_value(lines.join("\\P"), Vector3::new(at[0], at[1], 0.0));
        m.height = height;
        m.style = TEXT_STYLE.to_string();
        m.rectangle_width = 0.0;
        m.attachment_point = acadrust::entities::AttachmentPoint::MiddleCenter;
        self.add(EntityType::MText(Box::new(m)), layer);
    }
}

/// `text` in lines no wider than `width` for letters `height` high (about two thirds as
/// wide).
fn wrap(text: &str, width: f64, height: f64) -> Vec<String> {
    lines_of(text, ((width / (0.65 * height)) as usize).max(10))
}

/// `text` in lines of at most `max` letters, broken at spaces (a longer word stays whole).
fn lines_of(text: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > max {
            out.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// What the name of a room keeps clear of its walls on the sheet, mm: the walls drawn
/// over the axes and a little air.
const ROOM_LABEL_MARGIN: f64 = 400.0;
/// The letters of a room's name, mm high, and the smallest they may get.
const ROOM_LABEL_HEIGHT: f64 = 220.0;
const ROOM_LABEL_MIN: f64 = 140.0;

/// The name of a room in lines no wider than `width` (letters about 0.65 of their height
/// wide), and the height of its letters: `most`, less when its longest word does not fit,
/// but not under `least`.
fn room_label(name: &str, width: f64, [most, least]: [f64; 2]) -> (Vec<String>, f64) {
    let longest = name
        .split_whitespace()
        .map(|w| w.chars().count())
        .max()
        .unwrap_or(0)
        .max(1) as f64;
    let height = (width / (0.65 * longest)).clamp(least, most);
    let max = ((width / (0.65 * height)) as usize).max(1);
    (lines_of(name, max), height)
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// One variant: its storeys from the lowest up, each drawn below the one before.
pub(crate) struct Variant<'a> {
    c: &'a Value,
    pub levels: Vec<Level>,
    pub grid: Vec<GridAxis>,
    pub arch: Arch,
    /// Thickness of each wall type.
    walls: BTreeMap<String, WallType>,
    /// Kind, operation and size of each opening type.
    types: BTreeMap<String, Value>,
}

impl<'a> Variant<'a> {
    pub fn new(c: &'a Value) -> Result<Variant<'a>, String> {
        let de = |k: &str| c[k].clone();
        let mut levels: Vec<Level> =
            serde_json::from_value(de("levels")).map_err(|e| format!("levels: {e}"))?;
        levels.sort_by_key(|l| (l.elevation_mm.0, l.id.number()));
        let grid: Vec<GridAxis> =
            serde_json::from_value(de("grid")).map_err(|e| format!("grid: {e}"))?;
        let arch: Arch = serde_json::from_value(de("arch")).map_err(|e| format!("arch: {e}"))?;
        let walls = c["lib"]["wall_types"].as_array().into_iter().flatten();
        let walls = walls.filter_map(|t| serde_json::from_value::<WallType>(t.clone()).ok());
        let walls = walls.map(|t| (t.id.to_string(), t)).collect();
        let types = c["lib"]["opening_types"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| (t["id"].as_str().unwrap_or("").to_string(), t.clone()))
            .collect();
        Ok(Variant {
            c,
            levels,
            grid,
            arch,
            walls,
            types,
        })
    }

    /// How far a wall of the type `id` comes into the rooms from its axis, mm.
    pub fn inside(&self, id: &str) -> Option<f64> {
        self.walls.get(id).map(|t| t.faces()[0])
    }
}

/// What a sketch drew, laid over the plan made from it (red dashes): per storey of the
/// plan from the lowest up, its closed contours (rooms and stairs) and its lines (doors
/// and windows), in millimetres.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    pub storeys: Vec<OverlayStorey>,
}

/// One storey of an [`Overlay`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayStorey {
    pub contours: Vec<Vec<[f64; 2]>>,
    pub lines: Vec<[[f64; 2]; 2]>,
}

/// The DXF of the variants of `run` (`candidates.json`).
pub fn draw(run: &Value, label: &str) -> Result<CadDocument, String> {
    draw_over(run, label, None)
}

/// The bytes of the sheet: [`draw_over`] written as DXF. The same run gives the same
/// bytes: the writer puts no time and no random id in the file.
pub fn dxf(run: &Value, label: &str, sketch: Option<&Overlay>) -> Result<Vec<u8>, String> {
    let doc = draw_over(run, label, sketch)?;
    acadrust::DxfWriter::new(&doc)
        .write_to_vec()
        .map_err(|e| e.to_string())
}

/// Where the variants stand on the sheet: a column each, its storeys one under another.
struct Columns {
    /// The width of a column and the height of a storey, with room for the marks of axes.
    width: f64,
    height: f64,
    /// The top of the first storey, under the longest explanation.
    first: f64,
    /// The explanation of each variant in lines of the width of a column.
    explains: Vec<Vec<String>>,
}

impl Columns {
    fn of(variants: &[Variant]) -> Columns {
        let size = |v: &Variant, k: usize| {
            let f = &v.c["footprint"];
            num(&f[k + 2]) - num(&f[k])
        };
        let widest =
            |k: usize| variants.iter().map(|v| size(v, k)).fold(0.0, f64::max) + 2.0 * AXIS_OUT;
        let (width, height) = (widest(0), widest(1));
        let explains: Vec<Vec<String>> = variants
            .iter()
            .map(|v| wrap(v.c["explain"].as_str().unwrap_or(""), width, EXPLAIN_H))
            .collect();
        let lines = explains.iter().map(Vec::len).max().unwrap_or(0) as f64;
        Columns {
            width,
            height,
            first: -1700.0 - lines * EXPLAIN_H * 1.5 - 1200.0,
            explains,
        }
    }

    /// The left side of column `i`.
    fn left(&self, i: usize) -> f64 {
        i as f64 * (self.width + GAP)
    }

    /// The top of storey `li` of any variant.
    fn top(&self, li: usize) -> f64 {
        self.first - li as f64 * (self.height + STOREY_GAP)
    }

    /// The zero of the plan of variant `v`, column `i`, storey `li`: a point of the plan
    /// stands on the sheet this much farther.
    fn zero(&self, v: &Variant, i: usize, li: usize) -> [f64; 2] {
        let f = &v.c["footprint"];
        [
            self.left(i) + AXIS_OUT - num(&f[0]),
            self.top(li) - self.height + AXIS_OUT - num(&f[1]),
        ]
    }
}

/// How far the caption of a storey stands above its top.
const CAPTION_UP: f64 = 300.0;

/// What stands at a point of the sheet (PR 3.18): the variant, its storey, the point of
/// the plan and the room there.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub variant: String,
    /// The storey from the lowest up, from 0, and its name.
    pub level: usize,
    pub level_name: String,
    /// The point in the plan, mm.
    pub x: i64,
    pub y: i64,
    /// The id and the name of the room; none in a second light and outside the plan.
    pub room: Option<(String, String)>,
}

/// The place of the point `at` of the sheet [`dxf`] draws of `run`: the column that begins
/// left of it, the storey whose caption is above it. None for a run without variants.
pub fn place(run: &Value, at: [f64; 2]) -> Option<Place> {
    let cands = run["candidates"].as_array()?;
    let variants: Vec<Variant> = cands
        .iter()
        .map(Variant::new)
        .collect::<Result<_, _>>()
        .ok()?;
    let c = Columns::of(&variants);
    let i = (0..variants.len())
        .rev()
        .find(|&i| c.left(i) <= at[0])
        .unwrap_or(0);
    let v = variants.get(i)?;
    let level = (0..v.levels.len())
        .rev()
        .find(|&li| c.top(li) + CAPTION_UP >= at[1])
        .unwrap_or(0);
    let l = v.levels.get(level)?;
    let zero = c.zero(v, i, level);
    let (x, y) = (at[0] - zero[0], at[1] - zero[1]);
    let twice = |v: f64| (2.0 * v).round() as i64;
    let room = v
        .arch
        .spaces
        .iter()
        .filter(|s| s.level == l.id)
        .find(|s| holds(&s.contour, twice(x), twice(y)))
        .map(|s| (s.id.to_string(), s.name.clone()));
    Some(Place {
        variant: v.c["id"].as_str().unwrap_or("").to_string(),
        level,
        level_name: l.name.clone(),
        x: x.round() as i64,
        y: y.round() as i64,
        room,
    })
}

/// [`draw`], with the sketch the plan was made from over each storey (red dashes) and
/// the list of its changes under the column.
pub fn draw_over(
    run: &Value,
    label: &str,
    sketch: Option<&Overlay>,
) -> Result<CadDocument, String> {
    let word = |k: &str| words().get(k).cloned().unwrap_or_default();
    let cands = run["candidates"].as_array().ok_or("no candidates")?;
    let variants: Vec<Variant> = cands.iter().map(Variant::new).collect::<Result<_, _>>()?;
    let columns = Columns::of(&variants);
    let width = columns.width;
    let mut s = Sheet::new()?;
    let title = match sketch {
        None => fill(
            &word("title"),
            &[
                ("name", label.to_string()),
                ("seed", run["seed"].to_string()),
                ("count", cands.len().to_string()),
            ],
        ),
        Some(_) => fill(
            &word("sketch_title"),
            &[
                ("name", label.to_string()),
                (
                    "count",
                    cands
                        .first()
                        .and_then(|c| c["changes"].as_array())
                        .map_or(0, Vec::len)
                        .to_string(),
                ),
            ],
        ),
    };
    s.text(&title, [0.0, 0.0], 600.0, "TITLE");
    for (i, v) in variants.iter().enumerate() {
        let ox = columns.left(i);
        let head = fill(
            &word("variant"),
            &[("id", v.c["id"].as_str().unwrap_or("").to_string())],
        );
        s.text(&head, [ox, -1200.0], 500.0, "TITLE");
        for (k, line) in columns.explains[i].iter().enumerate() {
            let y = -1700.0 - (k as f64 + 1.0) * EXPLAIN_H * 1.5;
            s.text(line, [ox, y], EXPLAIN_H, "TITLE");
        }
        let frame = light_frame(&v.levels, &v.grid, &v.arch, &frame_rules());
        let top = v.levels.last().map(|l| l.id.clone());
        for (li, l) in v.levels.iter().enumerate() {
            let zero = columns.zero(v, i, li);
            let at = |p: [f64; 2]| [p[0] + zero[0], p[1] + zero[1]];
            let caption = fill(
                &word("storey"),
                &[
                    ("name", l.name.clone()),
                    (
                        "elevation",
                        format!("{:+.3}", l.elevation_mm.0 as f64 / 1000.0),
                    ),
                ],
            );
            let above = columns.top(li) + CAPTION_UP;
            s.text(&caption, [ox, above], 350.0, "TITLE");
            storey(
                &mut s,
                v,
                l,
                &at,
                &frame.columns,
                Some(&l.id) == top.as_ref(),
                &word,
            );
            if let Some(o) = sketch.and_then(|sk| sk.storeys.get(li)) {
                over(&mut s, o, &at);
            }
        }
        let y_top = columns.top(v.levels.len());
        s.text(
            &word("rate"),
            [ox, y_top + STOREY_GAP - 900.0],
            400.0,
            "TITLE",
        );
        if sketch.is_some() {
            let mut y = y_top + STOREY_GAP - 2000.0;
            s.text(&word("changes"), [ox, y], 350.0, "TITLE");
            for ch in v.c["changes"].as_array().into_iter().flatten() {
                for line in wrap(ch["text"].as_str().unwrap_or(""), width * 2.0, EXPLAIN_H) {
                    y -= EXPLAIN_H * 1.5;
                    s.text(&line, [ox, y], EXPLAIN_H, "TITLE");
                }
            }
        }
    }
    Ok(s.doc)
}

/// The rooms, doors, windows and stairs of one storey of the sketch as drawn.
fn over(s: &mut Sheet, o: &OverlayStorey, at: At) {
    for c in &o.contours {
        let pts: Vec<[f64; 2]> = c.iter().map(|p| at(*p)).collect();
        s.polyline(&pts, true, "SKETCH");
    }
    for [a, b] in &o.lines {
        s.line(at(*a), at(*b), "SKETCH");
    }
}

/// The places of the marks of the axes at `pos` (in order), at least `gap` apart and as
/// near their axes as that lets them.
fn spread(pos: &[f64], gap: f64) -> Vec<f64> {
    // Marks that touch stand together, their middle over the middle of their axes.
    let mut groups: Vec<(f64, usize)> = Vec::new();
    for (i, p) in pos.iter().enumerate() {
        let mut g = (p - i as f64 * gap, 1usize);
        while let Some(&(m, n)) = groups.last() {
            if m <= g.0 {
                break;
            }
            groups.pop();
            g = (
                (m * n as f64 + g.0 * g.1 as f64) / (n + g.1) as f64,
                n + g.1,
            );
        }
        groups.push(g);
    }
    groups
        .iter()
        .flat_map(|&(m, n)| std::iter::repeat_n(m, n))
        .enumerate()
        .map(|(i, m)| m + i as f64 * gap)
        .collect()
}

/// The least side of an opening in the floor of a storey the sheet names, mm: less is the
/// thickness of the walls between its rooms.
const OPEN_SIDE: i64 = 1000;

/// The rectangles of storey `l` over rooms of the storeys below that no room of its own
/// covers, the largest first: the opening over a room two storeys high, of two parts where
/// it is an L.
pub(crate) fn open_above(arch: &Arch, levels: &[Level], l: &Level) -> Vec<[i64; 4]> {
    let below = levels
        .iter()
        .filter(|x| x.elevation_mm < l.elevation_mm)
        .max_by_key(|x| x.elevation_mm);
    let Some(below) = below else {
        return Vec::new();
    };
    let rects = |id: &sikkatu_model::LvlId| -> Vec<&sikkatu_model::Space> {
        arch.spaces.iter().filter(|s| &s.level == id).collect()
    };
    let (own, under) = (rects(&l.id), rects(&below.id));
    let lines = |x: bool| -> Vec<i64> {
        let mut c: Vec<i64> = own
            .iter()
            .chain(&under)
            .flat_map(|s| &s.contour)
            .map(|q| if x { q.0 .0 } else { q.1 .0 })
            .collect();
        c.sort_unstable();
        c.dedup();
        c
    };
    let (xs, ys) = (lines(true), lines(false));
    let (nx, ny) = (xs.len().saturating_sub(1), ys.len().saturating_sub(1));
    let mut open: Vec<Vec<bool>> = (0..nx)
        .map(|i| {
            let on = |j: usize| {
                let (x, y) = (xs[i] + xs[i + 1], ys[j] + ys[j + 1]);
                let on = |v: &[&sikkatu_model::Space]| v.iter().any(|s| holds(&s.contour, x, y));
                on(&under) && !on(&own)
            };
            (0..ny).map(on).collect()
        })
        .collect();
    let mut out = Vec::new();
    while let Some([i0, j0, i1, j1]) = largest(&xs, &ys, &open, OPEN_SIDE) {
        for column in &mut open[i0..i1] {
            column[j0..j1].fill(false);
        }
        out.push([xs[i0], ys[j0], xs[i1], ys[j1]]);
    }
    out
}

/// Whether the point (`x`, `y`), given doubled so that the middle of two whole numbers is
/// one, lies in the contour `c`; it lies beside no corner of it.
fn holds(c: &[sikkatu_model::Xy], x: i64, y: i64) -> bool {
    (0..c.len()).fold(false, |on, i| {
        let (a, b) = (&c[i], &c[(i + 1) % c.len()]);
        let (ay, by) = (2 * a.1 .0, 2 * b.1 .0);
        on != ((ay > y) != (by > y) && 2 * a.0 .0 > x)
    })
}

/// The largest rectangle of the cells `on` between the lines `xs` and `ys` with sides of
/// at least `side`: its first and its last lines.
fn largest(xs: &[i64], ys: &[i64], on: &[Vec<bool>], side: i64) -> Option<[usize; 4]> {
    let (nx, ny) = (xs.len().saturating_sub(1), ys.len().saturating_sub(1));
    let mut best: Option<(i64, [usize; 4])> = None;
    for i in 0..nx {
        for j in 0..ny {
            // The widest run of cells of each height from this corner.
            let mut wide = nx;
            for jj in j..ny {
                let run = (i..wide).take_while(|&k| on[k][jj]).count();
                wide = i + run;
                if run == 0 {
                    break;
                }
                let (w, d) = (xs[wide] - xs[i], ys[jj + 1] - ys[j]);
                if w.min(d) >= side && best.is_none_or(|(a, _)| w * d > a) {
                    best = Some((w * d, [i, j, wide, jj + 1]));
                }
            }
        }
    }
    best.map(|(_, r)| r)
}

/// Where the name of a room goes: the box around it, and in a room with more corners, whose
/// middle may lie in another room, its largest rectangle (PR 3.16).
fn name_box(c: &[sikkatu_model::Xy]) -> [i64; 4] {
    let lines = |of: fn(&sikkatu_model::Xy) -> i64| -> Vec<i64> {
        let mut v: Vec<i64> = c.iter().map(of).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let (xs, ys) = (lines(|q| q.0 .0), lines(|q| q.1 .0));
    let ends = |v: &[i64]| {
        (
            v.first().copied().unwrap_or(0),
            v.last().copied().unwrap_or(0),
        )
    };
    let ((x0, x1), (y0, y1)) = (ends(&xs), ends(&ys));
    let square = (0..c.len()).all(|i| {
        let (a, b) = (&c[i], &c[(i + 1) % c.len()]);
        a.0 == b.0 || a.1 == b.1
    });
    if c.len() > 4 && square {
        let on: Vec<Vec<bool>> = (xs.windows(2))
            .map(|x| {
                (ys.windows(2))
                    .map(|y| holds(c, x[0] + x[1], y[0] + y[1]))
                    .collect()
            })
            .collect();
        if let Some([i, j, k, l]) = largest(&xs, &ys, &on, 1) {
            return [xs[i], ys[j], xs[k], ys[l]];
        }
    }
    [x0, y0, x1, y1]
}

/// A wall lower than this is a guard one looks over, drawn as its two faces.
const LOW_WALL: i64 = 1500;

/// Where a point of the plan is drawn.
type At<'a> = &'a dyn Fn([f64; 2]) -> [f64; 2];

/// The axes of `grid` over a house in the box `[x0, y0, x1, y1]`, with their marks: marks that
/// would cover each other move apart, the line of the axis bent to its mark (PR 3.16).
pub(crate) fn axes(s: &mut dyn Pen, grid: &[GridAxis], [x0, y0, x1, y1]: [f64; 4], at: At) {
    for dir in [sikkatu_model::GridDir::X, sikkatu_model::GridDir::Y] {
        let mut axes: Vec<&GridAxis> = grid.iter().filter(|g| g.dir == dir).collect();
        axes.sort_by_key(|g| g.pos_mm.0);
        let pos: Vec<f64> = axes.iter().map(|g| g.pos_mm.0 as f64).collect();
        for ((g, pos), m) in axes.iter().zip(&pos).zip(spread(&pos, 2.1 * AXIS_MARK)) {
            // Along the axis from its mark; across it the place of the axis or the mark.
            let pt = |along: f64, across: f64| {
                if dir == sikkatu_model::GridDir::X {
                    [across, y0 - AXIS_OUT + along]
                } else {
                    [x0 - AXIS_OUT + along, across]
                }
            };
            let far = if dir == sikkatu_model::GridDir::X {
                [*pos, y1]
            } else {
                [x1, *pos]
            };
            let bend = pt(AXIS_MARK + AXIS_BEND, *pos);
            s.line(at(pt(AXIS_MARK, m)), at(bend), "AXIS");
            s.line(at(bend), at(far), "AXIS");
            s.circle(at(pt(0.0, m)), AXIS_MARK, "AXIS");
            s.label(
                std::slice::from_ref(&g.label),
                at(pt(0.0, m)),
                300.0,
                "AXIS",
            );
        }
    }
}

/// One storey of a variant, placed by `at`.
pub(crate) fn storey(
    s: &mut dyn Pen,
    v: &Variant,
    l: &Level,
    at: At,
    columns: &[(i64, i64)],
    top: bool,
    word: &dyn Fn(&str) -> String,
) {
    let f = &v.c["footprint"];
    let around = [num(&f[0]), num(&f[1]), num(&f[2]), num(&f[3])];
    let [x0, y0, x1, y1] = around;
    axes(s, &v.grid, around, at);
    // Rooms: name and area.
    // The room of a stair needs no name over its treads.
    let bare = |x: &sikkatu_model::Space| {
        x.kind == sikkatu_model::RoomKind::Stair
            && (v.arch.stairs.iter()).any(|st| st.from == l.id || st.to == l.id)
    };
    for sp in (v.arch.spaces.iter()).filter(|x| x.level == l.id && !bare(x)) {
        let [lx, ly, hx, hy] = name_box(&sp.contour).map(|v| v as f64);
        let area = fill(
            &word("area"),
            &[("area", sikkatu_model::input::num(sp.net_area_m2.0))],
        );
        // The name in lines that fit the room between its walls (a long name such as
        // that of a hall of the second storey would cross them), smaller letters when
        // one word alone is wider.
        let (mut lines, height) = room_label(&sp.name, hx - lx - ROOM_LABEL_MARGIN, s.letters());
        lines.push(area);
        s.element(Some(sp.id.as_str()));
        s.label(
            &lines,
            at([(lx + hx) / 2.0, (ly + hy) / 2.0]),
            height,
            "ROOM",
        );
    }
    s.element(None);
    // The opening over a room two storeys high has no room of its storey: a cross in each
    // of its parts and its name in the largest (PR 3.16).
    let parts = open_above(&v.arch, &v.levels, l);
    let meets =
        |a: &[i64; 4], b: &[i64; 4]| a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3];
    for (n, r) in parts.iter().enumerate() {
        let (x0, y0, x1, y1) = (r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64);
        s.line(at([x0, y0]), at([x1, y1]), "ROOM");
        s.line(at([x0, y1]), at([x1, y0]), "ROOM");
        if parts[..n].iter().any(|q| meets(q, r)) {
            continue;
        }
        let width = x1 - x0 - ROOM_LABEL_MARGIN;
        let (lines, height) = room_label(&word("open_above"), width, s.letters());
        s.label(
            &lines,
            at([(x0 + x1) / 2.0, y0 + (y1 - y0) / 4.0]),
            height,
            "ROOM",
        );
    }
    // Walls less their openings, and the openings.
    for w in v.arch.walls.iter().filter(|w| w.level == l.id) {
        let ty = v.walls.get(w.wall_type.as_str());
        let t = ty.map_or(200.0, |t| t.thickness_mm.0 as f64);
        // The rooms are on the left of an outside wall; a covered one stands farther out (PR
        // 4.9).
        let [inside, core] = ty.map_or([t / 2.0; 2], WallType::faces);
        let middle = (inside - core) / 2.0;
        let a = [w.a.0 .0 as f64, w.a.1 .0 as f64];
        let b = [w.b.0 .0 as f64, w.b.1 .0 as f64];
        let len = ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt();
        if len == 0.0 {
            continue;
        }
        let d = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let left = [-d[1], d[0]];
        let p = |sx: f64, q: f64| {
            at([
                a[0] + d[0] * sx + left[0] * q,
                a[1] + d[1] * sx + left[1] * q,
            ])
        };
        let mut holes: Vec<&sikkatu_model::Opening> =
            v.arch.openings.iter().filter(|o| o.host == w.id).collect();
        holes.sort_by_key(|o| o.offset_mm.0);
        // The wall runs past its ends by half its thickness, so corners close; a covered one to
        // the faces of the one it meets.
        let end = |last: bool| match ty.and_then(|t| t.core_out_mm) {
            None => t / 2.0,
            Some(_) => match facade::corner(&v.arch.walls, w, last) {
                Some(true) => core,
                Some(false) => inside,
                None => 0.0,
            },
        };
        let mut from = -end(false);
        let mut pieces = Vec::new();
        for o in &holes {
            pieces.push((from, o.offset_mm.0 as f64));
            from = (o.offset_mm.0 + o.width_mm.0) as f64;
        }
        pieces.push((from, len + end(true)));
        s.element(Some(w.id.as_str()));
        for (u, w2) in pieces.into_iter().filter(|(u, w2)| w2 > u) {
            let faces = [p(u, -core), p(w2, -core), p(w2, inside), p(u, inside)];
            // The guard of a gallery is not a wall one cannot see past (PR 3.16).
            if w.least_height().0 < LOW_WALL {
                s.polyline(&faces, true, "WALL");
            } else {
                s.solid(&faces, "WALL");
            }
        }
        // What covers it: a facing that stands by itself is a wall, the rest are lines.
        let mut face = core;
        for (layer, out) in ty.map(WallType::outside_at).unwrap_or_default() {
            face = out[1];
            if layer.material.is_none() {
                continue;
            }
            let past = |last: bool| facade::past(&v.arch.walls, w, last, out);
            let mut from = -past(false);
            let mut pieces = Vec::new();
            for o in &holes {
                pieces.push((from, o.offset_mm.0 as f64));
                from = (o.offset_mm.0 + o.width_mm.0) as f64;
            }
            pieces.push((from, len + past(true)));
            for (u, z) in pieces.into_iter().filter(|(u, z)| z > u) {
                let ring = [p(u, -out[1]), p(z, -out[1]), p(z, -out[0]), p(u, -out[0])];
                match layer.stands {
                    true => s.solid(&ring, "WALL"),
                    false => s.polyline(&ring, true, "WALL"),
                }
            }
        }
        for o in holes {
            let (o0, o1) = (o.offset_mm.0 as f64, (o.offset_mm.0 + o.width_mm.0) as f64);
            let ty = v.types.get(o.opening_type.as_str());
            let op = ty.and_then(|t| t["operation"].as_str()).unwrap_or("");
            let layer = if o.kind == sikkatu_model::OpeningKind::Door {
                "DOOR"
            } else {
                "WINDOW"
            };
            s.element(Some(o.id.as_str()));
            s.line(p(o0, -face), p(o0, inside), layer);
            s.line(p(o1, -face), p(o1, inside), layer);
            match (o.kind, op) {
                (sikkatu_model::OpeningKind::Door, "hinged") => {
                    let sw = o.swing_or_default();
                    let sign = if sw.side == sikkatu_model::SwingSide::Left {
                        1.0
                    } else {
                        -1.0
                    };
                    let (hinge, free) = if sw.hinge == Jamb::A {
                        (o0, o1)
                    } else {
                        (o1, o0)
                    };
                    let wd = o1 - o0;
                    let h = p(hinge, if sign > 0.0 { inside } else { -core });
                    let open = [left[0] * sign, left[1] * sign];
                    let shut = if free > hinge { d } else { [-d[0], -d[1]] };
                    s.line(h, [h[0] + open[0] * wd, h[1] + open[1] * wd], layer);
                    // Counterclockwise from the shut leaf to the open one, or back.
                    let ccw = shut[0] * open[1] - shut[1] * open[0] > 0.0;
                    if ccw {
                        s.arc(h, wd, shut, open, layer);
                    } else {
                        s.arc(h, wd, open, shut, layer);
                    }
                }
                (sikkatu_model::OpeningKind::Door, _) => {
                    // Sliding leaves, one behind the other.
                    let mid = (o0 + o1) / 2.0;
                    let (q, by) = ([middle - t / 6.0, middle + t / 6.0], (o1 - o0) / 20.0);
                    s.line(p(o0, q[0]), p(mid + by, q[0]), layer);
                    s.line(p(mid - by, q[1]), p(o1, q[1]), layer);
                }
                _ => {
                    for q in [-core, middle, inside] {
                        s.line(p(o0, q), p(o1, q), layer);
                    }
                }
            }
        }
    }
    s.element(None);
    // Columns of the light frame on this storey's outline.
    for &(cx, cy) in columns {
        let (cx, cy) = (cx as f64, cy as f64);
        if cx < x0 || cx > x1 || cy < y0 || cy > y1 {
            continue;
        }
        let h = COLUMN / 2.0;
        s.solid(
            &[
                at([cx - h, cy - h]),
                at([cx + h, cy - h]),
                at([cx + h, cy + h]),
                at([cx - h, cy + h]),
            ],
            "COL",
        );
    }
    // Where the waste pipes go down through it: a filled octagon (PR 5.7).
    let n = v.levels.iter().position(|x| x.id == l.id);
    let risers = n.and_then(|n| v.c["risers"][n].as_array());
    for q in risers.into_iter().flatten() {
        let (cx, cy) = (num(&q[0]), num(&q[1]));
        let (r, half) = (RISER, RISER * RISER_SIDE);
        let ring = [
            [r, -half],
            [r, half],
            [half, r],
            [-half, r],
            [-r, half],
            [-r, -half],
            [-half, -r],
            [half, -r],
        ];
        s.solid(&ring.map(|[x, y]| at([cx + x, cy + y])), "DRAIN");
    }
    // Stairs from or to this storey.
    let height = |from: &sikkatu_model::LvlId, to: &sikkatu_model::LvlId| {
        let e = |id: &sikkatu_model::LvlId| {
            v.levels
                .iter()
                .find(|x| &x.id == id)
                .map_or(0, |x| x.elevation_mm.0)
        };
        e(to) - e(from)
    };
    for st in v
        .arch
        .stairs
        .iter()
        .filter(|x| x.from == l.id || x.to == l.id)
    {
        s.element(Some(st.id.as_str()));
        stair(s, st, height(&st.from, &st.to), at);
    }
    s.element(None);
    // The roof over the top storey.
    if top {
        for r in &v.arch.roofs {
            for plane in &r.planes {
                let pts: Vec<[f64; 2]> = plane
                    .points
                    .iter()
                    .map(|q| at([q.0 .0 as f64, q.1 .0 as f64]))
                    .collect();
                s.polyline(&pts, true, "ROOF");
            }
        }
    }
}

/// A stair in plan: its rectangle, the risers of its flights, its landings and the
/// line up the flights with an arrow at the top.
fn stair(s: &mut dyn Pen, st: &sikkatu_model::Stair, height: i64, at: At) {
    let (x0, y0) = (st.rect.min.0 .0 as f64, st.rect.min.1 .0 as f64);
    let (x1, y1) = (st.rect.max.0 .0 as f64, st.rect.max.1 .0 as f64);
    s.polyline(
        &[at([x0, y0]), at([x1, y0]), at([x1, y1]), at([x0, y1])],
        true,
        "STAIR",
    );
    let (run, corner, len, side): ([f64; 2], [f64; 2], f64, f64) = match st.start_or_default() {
        StairStart::XMin => ([1.0, 0.0], [x0, y0], x1 - x0, y1 - y0),
        StairStart::XMax => ([-1.0, 0.0], [x1, y1], x1 - x0, y1 - y0),
        StairStart::YMin => ([0.0, 1.0], [x1, y0], y1 - y0, x1 - x0),
        StairStart::YMax => ([0.0, -1.0], [x0, y1], y1 - y0, x1 - x0),
    };
    let left = [-run[1], run[0]];
    let pt = |a: f64, b: f64| {
        at([
            corner[0] + run[0] * a + left[0] * b,
            corner[1] + run[1] * a + left[1] * b,
        ])
    };
    let tread = st.tread_mm.0 as f64;
    let width = st.width_mm.0 as f64;
    let right = st.hand_or_default() == StairHand::Right;
    let flights = catalog::flights(st.kind, st.risers, height);
    let mut path: Vec<[f64; 2]> = Vec::new();
    match st.kind {
        StairKind::Straight => {
            let b0 = if right { 0.0 } else { side - width };
            let mut a = 0.0;
            for (k, &n) in flights.iter().enumerate() {
                if k > 0 {
                    // The landing ends where the next flight starts.
                    a += width;
                }
                for r in 0..n {
                    let x = a + f64::from(r) * tread;
                    s.line(pt(x, b0), pt(x, b0 + width), "STAIR");
                }
                if k == 0 {
                    path.push(pt(a, b0 + width / 2.0));
                }
                a += f64::from(n.saturating_sub(1)) * tread;
                path.push(pt(a, b0 + width / 2.0));
            }
        }
        StairKind::UShape => {
            let (first, second) = (flights[0], flights.get(1).copied().unwrap_or(0));
            let run1 = f64::from(first.saturating_sub(1)) * tread;
            let (b1, b2) = if right {
                (0.0, side - width)
            } else {
                (side - width, 0.0)
            };
            for r in 0..first {
                let x = f64::from(r) * tread;
                s.line(pt(x, b1), pt(x, b1 + width), "STAIR");
            }
            for r in 0..second {
                let x = run1 - f64::from(r) * tread;
                s.line(pt(x, b2), pt(x, b2 + width), "STAIR");
            }
            let land = (run1 + len) / 2.0;
            path.push(pt(0.0, b1 + width / 2.0));
            path.push(pt(land, b1 + width / 2.0));
            path.push(pt(land, b2 + width / 2.0));
            path.push(pt(
                run1 - f64::from(second.saturating_sub(1)) * tread,
                b2 + width / 2.0,
            ));
        }
    }
    s.polyline(&path, false, "STAIR");
    if let [.., p, q] = path.as_slice() {
        // The arrow at the top of the last flight.
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let n = (dx * dx + dy * dy).sqrt().max(1.0);
        let (ux, uy) = (dx / n * 250.0, dy / n * 250.0);
        s.polyline(
            &[
                [q[0] - ux - uy / 2.0, q[1] - uy + ux / 2.0],
                *q,
                [q[0] - ux + uy / 2.0, q[1] - uy - ux / 2.0],
            ],
            false,
            "STAIR",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The run of b01 of reference (`tests/plans/b01.seed1.json`).
    fn b01() -> Value {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/plans/b01.seed1.json");
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    /// The same run gives the same bytes, so a run made again does not change its sheet;
    /// a sketch laid over a storey draws its contours and lines on the layer SKETCH, over
    /// that storey of every variant.
    #[test]
    fn the_sheet_is_the_same_every_time() {
        let run = b01();
        assert_eq!(
            dxf(&run, "b01", None).unwrap(),
            dxf(&run, "b01", None).unwrap()
        );
        let square = vec![[0.0, 0.0], [3000.0, 0.0], [3000.0, 3000.0], [0.0, 3000.0]];
        let over = Overlay {
            storeys: vec![OverlayStorey {
                contours: vec![square],
                lines: vec![[[0.0, 1000.0], [0.0, 1900.0]]],
            }],
        };
        let plain = draw(&run, "b01").unwrap();
        let drawn = draw_over(&run, "b01", Some(&over)).unwrap();
        let on = |d: &CadDocument| {
            d.entities()
                .filter(|e| e.common().layer == "SKETCH")
                .count()
        };
        // Over the lowest storey of every variant.
        let columns = run["candidates"].as_array().unwrap().len();
        assert_eq!(on(&plain), 0);
        assert_eq!(on(&drawn), 2 * columns);
    }

    /// A long name breaks into lines that fit between the walls of its room; a word
    /// wider than the room makes the letters smaller, down to 140 mm.
    #[test]
    fn room_names_fit_their_rooms() {
        const SIZES: [f64; 2] = [ROOM_LABEL_HEIGHT, ROOM_LABEL_MIN];
        // "Hall of the second storey" in Russian, in a room 2.2 m wide inside.
        let hall = "\u{425}\u{43e}\u{43b}\u{43b} \u{432}\u{442}\u{43e}\u{440}\u{43e}\u{433}\u{43e} \u{44d}\u{442}\u{430}\u{436}\u{430}";
        let (lines, h) = room_label(hall, 2200.0 - ROOM_LABEL_MARGIN, SIZES);
        assert_eq!(h, ROOM_LABEL_HEIGHT);
        assert_eq!(lines.len(), 2, "{lines:?}");
        for l in &lines {
            assert!(l.chars().count() as f64 * 0.65 * h <= 1800.0, "{l}");
        }
        // A short name stays on one line.
        assert_eq!(room_label("Kitchen", 3000.0, SIZES).0, ["Kitchen"]);
        // One long word in a narrow room: smaller letters, never under the least.
        let (lines, h) = room_label("Storeroom", 1000.0, SIZES);
        assert_eq!(lines, ["Storeroom"]);
        assert!((ROOM_LABEL_MIN..ROOM_LABEL_HEIGHT).contains(&h), "{h}");
    }

    /// Marks of axes too near each other move apart evenly over the middle of their axes;
    /// the others stay where their axes are (PR 3.16).
    #[test]
    fn the_marks_of_close_axes_move_apart() {
        assert_eq!(
            spread(&[0.0, 5000.0, 5100.0, 9000.0], 1000.0),
            [0.0, 4550.0, 5550.0, 9000.0]
        );
        // The pair pushes a third one that comes to touch it.
        let m = spread(&[0.0, 200.0, 900.0], 1000.0);
        assert!(m.windows(2).all(|w| w[1] - w[0] >= 1000.0 - 1e-9), "{m:?}");
        assert!((m.iter().sum::<f64>() - 1100.0).abs() < 1e-6, "{m:?}");
        assert!(spread(&[], 1000.0).is_empty());
    }

    /// The floor no room of the upper storey covers is named and crossed out: a room taken
    /// away from the upper storey of b02 leaves its place open (PR 3.16).
    #[test]
    fn the_opening_over_a_high_room_is_found() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/plans/b02.seed1.json");
        let run: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let c = &run["candidates"][0];
        let mut v = Variant::new(c).unwrap();
        let up = v
            .levels
            .iter()
            .max_by_key(|l| l.elevation_mm)
            .unwrap()
            .clone();
        assert!(open_above(&v.arch, &v.levels, &up).is_empty());
        let at = v
            .arch
            .spaces
            .iter()
            .position(|s| s.level == up.id && s.kind == sikkatu_model::RoomKind::Bedroom)
            .unwrap();
        let room = v.arch.spaces.remove(at);
        let xs: Vec<i64> = room.contour.iter().map(|q| q.0 .0).collect();
        let ys: Vec<i64> = room.contour.iter().map(|q| q.1 .0).collect();
        let want = [
            *xs.iter().min().unwrap(),
            *ys.iter().min().unwrap(),
            *xs.iter().max().unwrap(),
            *ys.iter().max().unwrap(),
        ];
        assert_eq!(open_above(&v.arch, &v.levels, &up), [want]);
        // A balcony in the corner of the opening leaves an L: its two parts, the larger
        // first, no floor twice.
        let [x0, y0, x1, y1] = want;
        let (xm, ym) = ((x0 + x1) / 2, (y0 + y1) / 2);
        let at = |x: i64, y: i64| sikkatu_model::Xy(sikkatu_model::Mm(x), sikkatu_model::Mm(y));
        let mut balcony = room.clone();
        balcony.contour = vec![at(x0, y0), at(xm, y0), at(xm, ym), at(x0, ym)];
        v.arch.spaces.push(balcony);
        let area = |r: &[i64; 4]| (r[2] - r[0]) * (r[3] - r[1]);
        let parts = open_above(&v.arch, &v.levels, &up);
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert!(area(&parts[0]) >= area(&parts[1]));
        assert_eq!(
            parts.iter().map(area).sum::<i64>(),
            area(&want) - (xm - x0) * (ym - y0)
        );
        // The name of a room of this shape goes into its largest part, not into the
        // corner another room stands in; that of a plain one into its middle.
        let bent = [
            at(xm, y0),
            at(x1, y0),
            at(x1, y1),
            at(x0, y1),
            at(x0, ym),
            at(xm, ym),
        ];
        assert_eq!(name_box(&bent), parts[0]);
        assert_eq!(name_box(&room.contour), want);
        // Nothing is open over the lowest storey.
        let low = v
            .levels
            .iter()
            .min_by_key(|l| l.elevation_mm)
            .unwrap()
            .clone();
        assert!(open_above(&v.arch, &v.levels, &low).is_empty());
    }

    /// The group codes and values of a DXF in text.
    fn pairs(bytes: &[u8]) -> Vec<(String, String)> {
        let text = String::from_utf8_lossy(bytes);
        let lines: Vec<&str> = text.lines().collect();
        lines
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| (c[0].trim().to_string(), c[1].trim().to_string()))
            .collect()
    }

    /// The sheet of b01 reads in any CAD: every record and entity has a handle of its
    /// own, not 0; a label does not wrap (width 0, its middle on its point); the mark
    /// of an axis is a circle in a full line.
    #[test]
    fn the_sheet_is_a_sound_dxf() {
        let run = b01();
        let bytes = dxf(&run, "b01", None).unwrap();
        let p = pairs(&bytes);
        let mut seen = std::collections::BTreeSet::new();
        let mut kind = String::new();
        let (mut mtexts, mut circles) = (0, 0);
        let mut i = 0;
        while i < p.len() {
            let (code, value) = (&p[i].0, &p[i].1);
            match code.as_str() {
                "0" => kind = value.clone(),
                "5" | "105" => {
                    assert_ne!(u64::from_str_radix(value, 16).unwrap(), 0, "{kind}");
                    assert!(seen.insert(value.clone()), "{kind} {value}");
                }
                _ => {}
            }
            if code == "0" && (value == "MTEXT" || value == "CIRCLE") {
                // The fields of the entity, to the next one.
                let mut j = i + 1;
                let mut fields = Vec::new();
                while j < p.len() && p[j].0 != "0" {
                    fields.push(p[j].clone());
                    j += 1;
                }
                let get = |c: &str| fields.iter().find(|f| f.0 == c).map(|f| f.1.clone());
                if value == "MTEXT" && get("71").as_deref() == Some("5") {
                    assert_eq!(get("41").map(|w| w.parse::<f64>().unwrap()), Some(0.0));
                    mtexts += 1;
                }
                if value == "CIRCLE" {
                    assert_eq!(get("6").as_deref(), Some("Continuous"));
                    circles += 1;
                }
            }
            i += 1;
        }
        assert!(mtexts > 0 && circles > 0);
    }

    /// A text of a sheet read back: its layer, words, height and point.
    struct Read {
        layer: String,
        words: String,
        height: f64,
        x: f64,
        y: f64,
    }

    fn texts(bytes: &[u8]) -> Vec<Read> {
        acadrust::DxfReader::from_reader(std::io::Cursor::new(bytes.to_vec()))
            .and_then(|r| r.read())
            .unwrap()
            .entities()
            .filter_map(|e| {
                let (words, height, at) = match e {
                    EntityType::Text(t) => (t.value.clone(), t.height, t.insertion_point),
                    EntityType::MText(t) => (t.value.clone(), t.height, t.insertion_point),
                    _ => return None,
                };
                Some(Read {
                    layer: e.common().layer.clone(),
                    words,
                    height,
                    x: at.x,
                    y: at.y,
                })
            })
            .collect()
    }

    /// The id of a variant standing alone in a text (`c1` ... `c9`), as SikkatuCAD looks for
    /// it: no letter, digit, `_` or `-` beside it.
    fn variant_in(words: &str) -> Option<String> {
        let c: Vec<char> = words.chars().collect();
        let joins = |ch: Option<&char>| {
            ch.is_some_and(|ch| ch.is_alphanumeric() || *ch == '_' || *ch == '-')
        };
        (0..c.len().saturating_sub(1))
            .find(|&i| {
                c[i] == 'c'
                    && ('1'..='9').contains(&c[i + 1])
                    && !joins(i.checked_sub(1).and_then(|k| c.get(k)))
                    && !joins(c.get(i + 2))
            })
            .map(|i| c[i..i + 2].iter().collect())
    }

    /// What SikkatuCAD knows the sheet by, so that its answer (`answer.read`, PR 3.18) says
    /// what the user meant: do not change it without changing SikkatuCAD (`PlanSheet` there,
    /// `docs/API.md`, "An answer to a sheet of plans"). On the layer TITLE one text names the
    /// run, the largest texts with the id of a variant stand over the columns, and the texts
    /// larger than the explanations with names of rooms (layer ROOM) under them are the
    /// captions of the storeys. Read this way the sheet gives every name of a room the place
    /// [`place`] finds in the run: its variant, its storey, its name. In every language, and
    /// the sheet of a plan from a sketch too.
    #[test]
    fn sikkatucad_knows_the_sheet() {
        let read = |name: &str| -> Value {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../tests/plans/{name}.seed1.json"));
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
        };
        for name in ["b01", "b02", "b03", "b04", "b05", "b06"] {
            known(&read(name), name, None);
        }
        let run = read("b02");
        let sketch = Overlay {
            storeys: Vec::new(),
        };
        for lang in sikkatu_model::Lang::ALL {
            sikkatu_model::lang::with(lang, || {
                known(&run, &format!("b02 {lang:?}"), None);
                known(&run, &format!("b02 {lang:?}, sketch"), Some(&sketch));
            });
        }
        // No variants, no place.
        assert_eq!(
            place(&serde_json::json!({"candidates": []}), [0.0, 0.0]),
            None
        );
    }

    /// Reads the sheet of `run` as SikkatuCAD does and compares with [`place`].
    fn known(run: &Value, name: &str, sketch: Option<&Overlay>) {
        // The label of the sheet is the name of its run.
        let id = "plan-0123456789ab";
        let all = texts(&dxf(run, id, sketch).unwrap());
        let titles: Vec<&Read> = all.iter().filter(|t| t.layer == "TITLE").collect();
        let rooms: Vec<&Read> = all.iter().filter(|t| t.layer == "ROOM").collect();
        assert!(titles.iter().any(|t| t.words.contains(id)), "{name}");

        let named: Vec<(String, &Read)> = titles
            .iter()
            .filter_map(|t| variant_in(&t.words).map(|v| (v, *t)))
            .collect();
        let large = named.iter().map(|(_, t)| t.height).fold(0.0, f64::max);
        let mut heads: Vec<(String, &Read)> = named
            .into_iter()
            .filter(|(_, t)| t.height > large * 0.95)
            .collect();
        heads.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        let ids: Vec<&str> = heads.iter().map(|(v, _)| v.as_str()).collect();
        let want: Vec<&str> = run["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, want, "{name}");

        let mut met = 0;
        for (i, (variant, head)) in heads.iter().enumerate() {
            let right = heads.get(i + 1).map_or(f64::INFINITY, |(_, h)| h.x);
            let here = |t: &Read| t.x >= head.x - 1.0 && t.x < right - 1.0 && t.y < head.y;
            let under: Vec<&&Read> = titles
                .iter()
                .filter(|t| here(t) && t.height < head.height * 0.99)
                .collect();
            let small = under.iter().map(|t| t.height).fold(f64::INFINITY, f64::min);
            let mut captions: Vec<&&&Read> =
                under.iter().filter(|t| t.height > small * 1.2).collect();
            captions.sort_by(|a, b| b.y.total_cmp(&a.y));
            let ours: Vec<&&Read> = rooms.iter().filter(|t| here(t)).collect();
            let storeys: Vec<&&&Read> = captions
                .iter()
                .enumerate()
                .filter(|(k, t)| {
                    let below = captions.get(k + 1).map_or(f64::NEG_INFINITY, |n| n.y);
                    ours.iter().any(|r| r.y < t.y && r.y > below)
                })
                .map(|(_, t)| *t)
                .collect();
            let c = &run["candidates"][i];
            let levels = c["levels"].as_array().unwrap();
            assert_eq!(storeys.len(), levels.len(), "{name} {variant}");
            for r in ours {
                let level = storeys.iter().rposition(|s| s.y >= r.y).unwrap();
                let p = place(run, [r.x, r.y]).unwrap();
                assert_eq!(
                    (p.variant.as_str(), p.level),
                    (variant.as_str(), level),
                    "{name}: {}",
                    r.words
                );
                assert!(storeys[level].words.contains(&p.level_name));
                // The opening over a high room has a name and is no room.
                let open = words().get("open_above").cloned().unwrap_or_default();
                let found = p.room.map_or(open, |(_, name)| name);
                // The name of the room begins as its label does: a long one breaks into
                // lines, and its area follows on a line of its own.
                let first = r.words.split("\\P").next().unwrap();
                assert!(found.starts_with(first), "{name}: {found} / {}", r.words);
                met += 1;
            }
        }
        assert!(met > 0, "{name}");
    }
}
