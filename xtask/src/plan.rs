// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plans of the briefs (PR 3.5): `cargo xtask plan-golden` and
//! `cargo xtask plan-sheet`.
//!
//! * `plan-golden [bNN] [--update]`: for b01-b06, reads the brief in a new project with
//!   `--llm replay:tests/briefs/bNN.replay.json`; an incomplete brief (b04-b06) then gets
//!   the reply of the client to its questions, `tests/plans/bNN.answer.txt`, read with
//!   `--llm off`. The summary is confirmed, `plan.generate {seed: 1}` runs, and
//!   `runs/plan-<hash>/candidates.json` is compared with `tests/plans/bNN.seed1.json`
//!   byte for byte. `--update` writes the files anew (not in CI).
//! * `plan-sheet bNN | --sketch pNN | --candidates FILE [--out FILE]`: the variants of
//!   the brief `bNN` (made as above), the plan of the sketch `pNN` (made as
//!   `sketch-golden` makes it, the sketch drawn over each storey in red dashes and the
//!   list of changes under the column) or of a `candidates.json` as one DXF in
//!   millimetres: a column per
//!   variant, its storeys one under another, each with its axes, walls, doors with their
//!   swing, windows, stair, columns of the light frame, rooms with their names and
//!   areas, the roof over the top storey; above each column the explanation of the
//!   variant, under it a line for the owner's mark. By default the file goes to
//!   `target/plan-sheet/<name>.dxf`.

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI};
use std::fs;
use std::path::{Path, PathBuf};

use acadrust::document::CadDocument;
use acadrust::entities::{
    Arc, BoundaryEdge, BoundaryPath, Circle, EntityType, Hatch, Line, LwPolyline, LwVertex, MText,
    PolylineEdge, Text,
};
use acadrust::tables::{Layer, LineType, LineTypeElement, TextStyle};
use acadrust::types::{Color, DxfVersion, Vector2, Vector3};
use serde_json::{json, Value};
use sikkatu_model::frame::{frame_rules, light_frame};
use sikkatu_model::{catalog, Arch, GridAxis, Jamb, Level, StairHand, StairKind, StairStart};
use sikkatu_ops::dispatch;
use sikkatu_verify::plan::{fill, plan_texts};

use crate::brief::{read_brief, replies, TempDir};

/// The briefs with a plan of reference.
pub const PLANS: [&str; 6] = ["b01", "b02", "b03", "b04", "b05", "b06"];

/// The seed of the plans of reference.
pub const SEED: u64 = 1;

fn call(op: &str, args: Value, project: &Path, llm: Option<&str>) -> sikkatu_ops::Call {
    let mut c = sikkatu_ops::Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.llm = llm.map(str::to_string);
    c
}

fn must(r: sikkatu_ops::Reply, what: &str) -> Result<Value, String> {
    match (r.ok, r.result.clone()) {
        (true, Some(v)) => Ok(v),
        _ => Err(format!("{what}: {}", r.to_json())),
    }
}

/// The bytes of `candidates.json` of the brief `name`: read in a new project under
/// `dir`, answered, confirmed and planned with seed 1.
pub fn plan_bytes(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    let root = crate::workspace_root();
    let briefs = root.join("tests/briefs");
    let text = fs::read_to_string(briefs.join(format!("{name}.txt")))
        .map_err(|e| format!("{name}.txt: {e}"))?;
    let replay = briefs.join(format!("{name}.replay.json"));
    read_brief(dir, name, &text, &format!("replay:{}", replay.display()))?;
    let p = dir.join(name);
    let e = crate::brief::env();
    let answer = root.join(format!("tests/plans/{name}.answer.txt"));
    if answer.exists() {
        let text = fs::read_to_string(&answer).map_err(|e| format!("{name}: {e}"))?;
        for reply in replies(&text) {
            let c = call("brief.parse", json!({"text": reply}), &p, Some("off"));
            must(
                dispatch(&c, &e),
                &format!("{name}: brief.parse of the answer"),
            )?;
        }
    }
    let s = must(
        dispatch(&call("brief.summary", json!({}), &p, None), &e),
        &format!("{name}: brief.summary"),
    )?;
    let hash = s["summary_hash"].as_str().unwrap_or_default().to_string();
    let confirm = json!({"summary_hash": hash, "owner_reply": "yes"});
    must(
        dispatch(&call("brief.confirm", confirm, &p, None), &e),
        &format!("{name}: brief.confirm"),
    )?;
    let r = must(
        dispatch(
            &call("plan.generate", json!({"seed": SEED}), &p, Some("off")),
            &e,
        ),
        &format!("{name}: plan.generate"),
    )?;
    let run = r["run"].as_str().unwrap_or_default();
    fs::read(p.join(format!("runs/{run}/candidates.json"))).map_err(|e| format!("{name}: {e}"))
}

fn names(args: &[String]) -> Result<Vec<&'static str>, String> {
    let asked: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if asked.is_empty() {
        return Ok(PLANS.to_vec());
    }
    asked
        .iter()
        .map(|a| {
            PLANS
                .iter()
                .copied()
                .find(|b| b == a)
                .ok_or_else(|| format!("no plan of reference for {a}: {}", PLANS.join(", ")))
        })
        .collect()
}

/// `cargo xtask plan-golden [bNN] [--update]`.
pub fn golden(args: &[String]) -> i32 {
    let update = args.iter().any(|a| a == "--update");
    let list = match names(args) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("plan-golden: {e}");
            return 2;
        }
    };
    let dir = crate::workspace_root().join("tests/plans");
    let mut failed = 0;
    for name in list {
        let tmp = match TempDir::new("plan") {
            Ok(t) => t,
            Err(e) => {
                eprintln!("plan-golden: {e}");
                return 1;
            }
        };
        let bytes = match plan_bytes(tmp.path(), name) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("plan-golden: {e}");
                failed += 1;
                continue;
            }
        };
        let sha = sikkatu_model::sha256_hex(&bytes);
        let count = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v["candidates"].as_array().map(Vec::len))
            .unwrap_or(0);
        let path = dir.join(format!("{name}.seed1.json"));
        if update {
            let wrote = fs::create_dir_all(&dir).and_then(|_| fs::write(&path, &bytes));
            match wrote {
                Ok(()) => println!(
                    "plan-golden: wrote tests/plans/{name}.seed1.json, {count} variants, sha256 {}",
                    sha.as_str()
                ),
                Err(e) => {
                    eprintln!("plan-golden: {}: {e}", path.display());
                    failed += 1;
                }
            }
            continue;
        }
        match fs::read(&path) {
            Ok(want) if want == bytes => println!(
                "plan-golden: {name} matches, {count} variants, sha256 {}",
                sha.as_str()
            ),
            Ok(want) => {
                let line = String::from_utf8_lossy(&want)
                    .lines()
                    .zip(String::from_utf8_lossy(&bytes).lines())
                    .position(|(a, b)| a != b)
                    .map_or(0, |n| n + 1);
                eprintln!(
                    "plan-golden: {name} differs from tests/plans/{name}.seed1.json from line {line} (sha256 {} here, {} there)",
                    sha.as_str(),
                    sikkatu_model::sha256_hex(&want).as_str()
                );
                failed += 1;
            }
            Err(e) => {
                eprintln!("plan-golden: {}: {e}", path.display());
                failed += 1;
            }
        }
    }
    i32::from(failed > 0)
}

/// `cargo xtask plan-sheet bNN | --candidates FILE [--out FILE]`.
pub fn sheet(args: &[String]) -> i32 {
    let mut out: Option<PathBuf> = None;
    let mut file: Option<PathBuf> = None;
    let mut name: Option<String> = None;
    let mut sketch: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "--candidates" if i + 1 < args.len() => {
                let v = PathBuf::from(&args[i + 1]);
                if args[i] == "--out" {
                    out = Some(v);
                } else {
                    file = Some(v);
                }
                i += 1;
            }
            "--sketch" if i + 1 < args.len() => {
                sketch = Some(args[i + 1].clone());
                i += 1;
            }
            a if !a.starts_with("--") && name.is_none() => name = Some(a.to_string()),
            a => {
                eprintln!("plan-sheet: unexpected {a:?}");
                eprintln!(
                    "usage: cargo xtask plan-sheet bNN | --sketch pNN | --candidates FILE [--out FILE]"
                );
                return 2;
            }
        }
        i += 1;
    }
    let mut drawn: Option<sikkatu_brief::sketch::Sketch> = None;
    let (label, bytes) = match (&name, &file, &sketch) {
        (None, None, Some(n)) => {
            let tmp = match TempDir::new("sheet") {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("plan-sheet: {e}");
                    return 1;
                }
            };
            let path = crate::workspace_root().join(format!("tests/sketch/{n}.dxf"));
            match fs::read(&path)
                .map_err(|e| format!("{}: {e}", path.display()))
                .and_then(|b| sikkatu_brief::sketch::read(&b).map_err(|e| e.0))
            {
                Ok(s) => drawn = Some(s),
                Err(e) => {
                    eprintln!("plan-sheet: {e}");
                    return 1;
                }
            }
            match crate::sketch::plan_bytes(tmp.path(), n) {
                Ok(b) => (n.clone(), b),
                Err(e) => {
                    eprintln!("plan-sheet: {e}");
                    return 1;
                }
            }
        }
        (Some(n), None, None) => {
            let tmp = match TempDir::new("sheet") {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("plan-sheet: {e}");
                    return 1;
                }
            };
            match plan_bytes(tmp.path(), n) {
                Ok(b) => (n.clone(), b),
                Err(e) => {
                    eprintln!("plan-sheet: {e}");
                    return 1;
                }
            }
        }
        (None, Some(f), None) => match fs::read(f) {
            Ok(b) => ("candidates".to_string(), b),
            Err(e) => {
                eprintln!("plan-sheet: {}: {e}", f.display());
                return 1;
            }
        },
        _ => {
            eprintln!(
                "usage: cargo xtask plan-sheet bNN | --sketch pNN | --candidates FILE [--out FILE]"
            );
            return 2;
        }
    };
    let run: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("plan-sheet: {e}");
            return 1;
        }
    };
    let doc = match draw_over(&run, &label, drawn.as_ref()) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("plan-sheet: {e}");
            return 1;
        }
    };
    let path = out.unwrap_or_else(|| {
        crate::workspace_root()
            .join("target/plan-sheet")
            .join(format!("{label}.dxf"))
    });
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    match acadrust::DxfWriter::new(&doc).write_to_file(&path) {
        Ok(()) => {
            let n = run["candidates"].as_array().map_or(0, Vec::len);
            if drawn.is_some() {
                let changes = run["candidates"][0]["changes"]
                    .as_array()
                    .map_or(0, Vec::len);
                println!(
                    "plan-sheet: wrote {} (the plan over its sketch, {changes} changes)",
                    path.display()
                );
            } else {
                println!("plan-sheet: wrote {} ({n} variants)", path.display());
            }
            0
        }
        Err(e) => {
            eprintln!("plan-sheet: {}: {e}", path.display());
            1
        }
    }
}

// ---------------------------------------------------------------- the drawing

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
/// The mark of a column of the light frame.
const COLUMN: f64 = 200.0;

const LAYERS: [(&str, Color, &str); 10] = [
    ("SKETCH", Color::RED, LT_ROOF),
    ("AXIS", Color::MAGENTA, LT_AXIS),
    ("WALL", Color::WHITE, ""),
    ("WINDOW", Color::CYAN, ""),
    ("DOOR", Color::YELLOW, ""),
    ("STAIR", Color::GREEN, ""),
    ("COL", Color::RED, ""),
    ("ROOF", Color::BLUE, LT_ROOF),
    ("ROOM", Color::WHITE, ""),
    ("TITLE", Color::WHITE, ""),
];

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
        self.add(EntityType::Hatch(h), layer);
        self.polyline(pts, true, layer);
    }

    fn text(&mut self, value: &str, at: [f64; 2], height: f64, layer: &str) {
        let mut t = Text::with_value(value, Vector3::new(at[0], at[1], 0.0)).with_height(height);
        t.style = TEXT_STYLE.to_string();
        self.add(EntityType::Text(t), layer);
    }

    /// Text in lines (`\P`), its middle at `at`, or its top left corner there with a
    /// width to wrap to. Without a width the text does not wrap (a width of 0; the
    /// default of 10 would break a label at its spaces).
    fn mtext(&mut self, value: &str, at: [f64; 2], height: f64, wrap: Option<f64>, layer: &str) {
        let mut m = MText::with_value(value, Vector3::new(at[0], at[1], 0.0));
        m.height = height;
        m.style = TEXT_STYLE.to_string();
        match wrap {
            Some(w) => {
                m.rectangle_width = w;
                m.attachment_point = acadrust::entities::AttachmentPoint::TopLeft;
            }
            None => {
                m.rectangle_width = 0.0;
                m.attachment_point = acadrust::entities::AttachmentPoint::MiddleCenter;
            }
        }
        self.add(EntityType::MText(m), layer);
    }

    /// A circle in a full line, whatever the line type of its layer (the mark of an
    /// axis on the layer of the dash-dotted axes).
    fn circle(&mut self, at: [f64; 2], r: f64, layer: &str) {
        let mut e = EntityType::Circle(Circle::from_center_radius(
            Vector3::new(at[0], at[1], 0.0),
            r,
        ));
        e.common_mut().linetype = "Continuous".to_string();
        self.add(e, layer);
    }

    /// A counterclockwise arc from the direction `from` to `to` (unit vectors along
    /// the axes).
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
/// wide), and the height of its letters: 220 mm, less when its longest word does not fit,
/// but not under 140 mm.
fn room_label(name: &str, width: f64) -> (Vec<String>, f64) {
    let longest = name
        .split_whitespace()
        .map(|w| w.chars().count())
        .max()
        .unwrap_or(0)
        .max(1) as f64;
    let height = (width / (0.65 * longest)).clamp(ROOM_LABEL_MIN, ROOM_LABEL_HEIGHT);
    let max = ((width / (0.65 * height)) as usize).max(1);
    (lines_of(name, max), height)
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// One variant: its storeys from the lowest up, each drawn below the one before.
struct Variant<'a> {
    c: &'a Value,
    levels: Vec<Level>,
    grid: Vec<GridAxis>,
    arch: Arch,
    /// Thickness of each wall type.
    thick: BTreeMap<String, f64>,
    /// Kind, operation and size of each opening type.
    types: BTreeMap<String, Value>,
}

impl<'a> Variant<'a> {
    fn new(c: &'a Value) -> Result<Variant<'a>, String> {
        let de = |k: &str| c[k].clone();
        let mut levels: Vec<Level> =
            serde_json::from_value(de("levels")).map_err(|e| format!("levels: {e}"))?;
        levels.sort_by_key(|l| (l.elevation_mm.0, l.id.number()));
        let grid: Vec<GridAxis> =
            serde_json::from_value(de("grid")).map_err(|e| format!("grid: {e}"))?;
        let arch: Arch = serde_json::from_value(de("arch")).map_err(|e| format!("arch: {e}"))?;
        let thick = c["lib"]["wall_types"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| {
                (
                    t["id"].as_str().unwrap_or("").to_string(),
                    num(&t["thickness_mm"]),
                )
            })
            .collect();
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
            thick,
            types,
        })
    }
}

/// The DXF of the variants of `run` (`candidates.json`).
pub fn draw(run: &Value, label: &str) -> Result<CadDocument, String> {
    draw_over(run, label, None)
}

/// [`draw`], with the sketch the plan was made from over each storey (red dashes) and
/// the list of its changes under the column.
pub fn draw_over(
    run: &Value,
    label: &str,
    sketch: Option<&sikkatu_brief::sketch::Sketch>,
) -> Result<CadDocument, String> {
    let texts = plan_texts();
    let word = |k: &str| texts.sheet.get(k).cloned().unwrap_or_default();
    let cands = run["candidates"].as_array().ok_or("no candidates")?;
    let variants: Vec<Variant> = cands.iter().map(Variant::new).collect::<Result<_, _>>()?;
    let size = |v: &Variant, k: usize| {
        let f = &v.c["footprint"];
        num(&f[k + 2]) - num(&f[k])
    };
    let width = variants.iter().map(|v| size(v, 0)).fold(0.0, f64::max) + 2.0 * AXIS_OUT;
    let height = variants.iter().map(|v| size(v, 1)).fold(0.0, f64::max) + 2.0 * AXIS_OUT;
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
    // The explanations wrapped to the width of a column; the storeys start under the
    // longest.
    let explains: Vec<Vec<String>> = variants
        .iter()
        .map(|v| wrap(v.c["explain"].as_str().unwrap_or(""), width, EXPLAIN_H))
        .collect();
    let lines = explains.iter().map(Vec::len).max().unwrap_or(0) as f64;
    let first = -1700.0 - lines * EXPLAIN_H * 1.5 - 1200.0;
    for (i, v) in variants.iter().enumerate() {
        let ox = i as f64 * (width + GAP);
        let head = fill(
            &word("variant"),
            &[("id", v.c["id"].as_str().unwrap_or("").to_string())],
        );
        s.text(&head, [ox, -1200.0], 500.0, "TITLE");
        for (k, line) in explains[i].iter().enumerate() {
            let y = -1700.0 - (k as f64 + 1.0) * EXPLAIN_H * 1.5;
            s.text(line, [ox, y], EXPLAIN_H, "TITLE");
        }
        let frame = light_frame(&v.levels, &v.grid, &v.arch, &frame_rules());
        let top = v.levels.last().map(|l| l.id.clone());
        let mut y_top = first;
        let storeys = sketch.map(|sk| sk.storeys()).unwrap_or_default();
        for (li, l) in v.levels.iter().enumerate() {
            // The lower left corner of the outline of this storey on the sheet.
            let f = &v.c["footprint"];
            let base = [
                ox + AXIS_OUT - num(&f[0]),
                y_top - height + AXIS_OUT - num(&f[1]),
            ];
            let at = |p: [f64; 2]| [p[0] + base[0], p[1] + base[1]];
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
            s.text(&caption, [ox, y_top + 300.0], 350.0, "TITLE");
            storey(
                &mut s,
                v,
                l,
                &at,
                &frame.columns,
                Some(&l.id) == top.as_ref(),
                &word,
            );
            if let (Some(sk), Some(&k)) = (sketch, storeys.get(li)) {
                over(&mut s, sk, k, &at);
            }
            y_top -= height + STOREY_GAP;
        }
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

/// The rooms, doors, windows and stairs of storey `k` of the sketch as drawn.
fn over(
    s: &mut Sheet,
    sk: &sikkatu_brief::sketch::Sketch,
    k: u8,
    at: &dyn Fn([f64; 2]) -> [f64; 2],
) {
    let pt = |x: i64, y: i64| at([x as f64, y as f64]);
    for c in sk
        .rooms
        .iter()
        .chain(sk.stairs.iter())
        .filter(|c| c.storey == k)
    {
        let pts: Vec<[f64; 2]> = c.pts.iter().map(|p| pt(p.x, p.y)).collect();
        s.polyline(&pts, true, "SKETCH");
    }
    for o in sk.openings.iter().filter(|o| o.storey == k) {
        s.line(pt(o.a.x, o.a.y), pt(o.b.x, o.b.y), "SKETCH");
    }
}

/// One storey of a variant, placed by `at`.
fn storey(
    s: &mut Sheet,
    v: &Variant,
    l: &Level,
    at: &dyn Fn([f64; 2]) -> [f64; 2],
    columns: &[(i64, i64)],
    top: bool,
    word: &dyn Fn(&str) -> String,
) {
    let f = &v.c["footprint"];
    let (x0, y0, x1, y1) = (num(&f[0]), num(&f[1]), num(&f[2]), num(&f[3]));
    // Axes with their marks.
    for g in &v.grid {
        let pos = g.pos_mm.0 as f64;
        let (a, b) = if g.dir == sikkatu_model::GridDir::X {
            ([pos, y0 - AXIS_OUT + AXIS_MARK], [pos, y1])
        } else {
            ([x0 - AXIS_OUT + AXIS_MARK, pos], [x1, pos])
        };
        s.line(at(a), at(b), "AXIS");
        let m = if g.dir == sikkatu_model::GridDir::X {
            [pos, y0 - AXIS_OUT]
        } else {
            [x0 - AXIS_OUT, pos]
        };
        s.circle(at(m), AXIS_MARK, "AXIS");
        s.mtext(&g.label, at(m), 300.0, None, "AXIS");
    }
    // Rooms: name and area.
    for sp in v.arch.spaces.iter().filter(|x| x.level == l.id) {
        let xs = sp.contour.iter().map(|p| p.0 .0 as f64);
        let ys = sp.contour.iter().map(|p| p.1 .0 as f64);
        let (lx, hx) = (
            xs.clone().fold(f64::MAX, f64::min),
            xs.fold(f64::MIN, f64::max),
        );
        let (ly, hy) = (
            ys.clone().fold(f64::MAX, f64::min),
            ys.fold(f64::MIN, f64::max),
        );
        let area = fill(
            &word("area"),
            &[("area", sikkatu_model::input::num(sp.net_area_m2.0))],
        );
        // The name in lines that fit the room between its walls (a long name such as
        // that of a hall of the second storey would cross them), smaller letters when
        // one word alone is wider.
        let (lines, height) = room_label(&sp.name, hx - lx - ROOM_LABEL_MARGIN);
        s.mtext(
            &format!("{}\\P{area}", lines.join("\\P")),
            at([(lx + hx) / 2.0, (ly + hy) / 2.0]),
            height,
            None,
            "ROOM",
        );
    }
    // Walls less their openings, and the openings.
    for w in v.arch.walls.iter().filter(|w| w.level == l.id) {
        let t = v.thick.get(w.wall_type.as_str()).copied().unwrap_or(200.0);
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
        // The wall runs past its ends by half its thickness, so corners close.
        let mut from = -t / 2.0;
        let mut pieces = Vec::new();
        for o in &holes {
            pieces.push((from, o.offset_mm.0 as f64));
            from = (o.offset_mm.0 + o.width_mm.0) as f64;
        }
        pieces.push((from, len + t / 2.0));
        for (u, w2) in pieces.into_iter().filter(|(u, w2)| w2 > u) {
            s.solid(
                &[
                    p(u, -t / 2.0),
                    p(w2, -t / 2.0),
                    p(w2, t / 2.0),
                    p(u, t / 2.0),
                ],
                "WALL",
            );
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
            s.line(p(o0, -t / 2.0), p(o0, t / 2.0), layer);
            s.line(p(o1, -t / 2.0), p(o1, t / 2.0), layer);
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
                    let h = p(hinge, sign * t / 2.0);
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
                    s.line(p(o0, -t / 6.0), p(mid + (o1 - o0) / 20.0, -t / 6.0), layer);
                    s.line(p(mid - (o1 - o0) / 20.0, t / 6.0), p(o1, t / 6.0), layer);
                }
                _ => {
                    for q in [-t / 2.0, 0.0, t / 2.0] {
                        s.line(p(o0, q), p(o1, q), layer);
                    }
                }
            }
        }
    }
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
        stair(s, st, height(&st.from, &st.to), at);
    }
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
fn stair(s: &mut Sheet, st: &sikkatu_model::Stair, height: i64, at: &dyn Fn([f64; 2]) -> [f64; 2]) {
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

    /// A long name breaks into lines that fit between the walls of its room; a word
    /// wider than the room makes the letters smaller, down to 140 mm.
    #[test]
    fn room_names_fit_their_rooms() {
        // "Hall of the second storey" in Russian, in a room 2.2 m wide inside.
        let hall = "\u{425}\u{43e}\u{43b}\u{43b} \u{432}\u{442}\u{43e}\u{440}\u{43e}\u{433}\u{43e} \u{44d}\u{442}\u{430}\u{436}\u{430}";
        let (lines, h) = room_label(hall, 2200.0 - ROOM_LABEL_MARGIN);
        assert_eq!(h, ROOM_LABEL_HEIGHT);
        assert_eq!(lines.len(), 2, "{lines:?}");
        for l in &lines {
            assert!(l.chars().count() as f64 * 0.65 * h <= 1800.0, "{l}");
        }
        // A short name stays on one line.
        assert_eq!(room_label("Kitchen", 3000.0).0, ["Kitchen"]);
        // One long word in a narrow room: smaller letters, never under the least.
        let (lines, h) = room_label("Storeroom", 1000.0);
        assert_eq!(lines, ["Storeroom"]);
        assert!((ROOM_LABEL_MIN..ROOM_LABEL_HEIGHT).contains(&h), "{h}");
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
        let path = crate::workspace_root().join("tests/plans/b01.seed1.json");
        let run: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let doc = draw(&run, "b01").unwrap();
        let bytes = acadrust::DxfWriter::new(&doc).write_to_vec().unwrap();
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
}
