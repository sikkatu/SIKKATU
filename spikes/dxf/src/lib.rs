// SPDX-License-Identifier: AGPL-3.0-or-later
//! S-DXF probe (PR 0.3): DXF write and read back through `acadrust` 0.6.9
//! (version AC1027).
//!
//! `build_probe_doc` builds one test sheet the way the drawing rules propose it: a plan
//! at 1:1 in model space, in millimetres, with an A3 frame and a title drawn at the
//! sheet scale 1:50 (rule 2), and the same plan once more through a paper layout `A3`
//! with a viewport at 1:50, so that SikkatuCAD shows which of the two it opens. Layers
//! carry the names of the layer table of the rules (`AXIS`, `WALL`, `HATCH-CUT`, ...).
//! Tests in `tests/roundtrip.rs` write the sheet to disk, read it back with the same
//! crate and compare every element.
use acadrust::document::CadDocument;
use acadrust::entities::{
    Arc, BoundaryEdge, BoundaryPath, Circle, Dimension, DimensionLinear, EntityType, Hatch,
    HatchPatternLine, Insert, Line, LwPolyline, LwVertex, MText, PolylineEdge, Table, TableCell,
    Text, Viewport,
};
use acadrust::tables::{AppId, DimStyle, Layer, LineType, LineTypeElement, TextStyle};
use acadrust::types::{Color, DxfVersion, Vector2, Vector3};
use acadrust::xdata::{ExtendedDataRecord, XDataValue};
use acadrust::BlockRecord;

/// `$INSUNITS` of millimetres.
pub const INSUNITS_MM: i16 = 4;

/// The scale of the sheet: 1:50, model millimetres per paper millimetre.
pub const SCALE: f64 = 50.0;

pub const LAYER_WALLS: &str = "WALL";
pub const LAYER_TEXT: &str = "TEXT";
pub const LAYER_AXIS: &str = "AXIS";
pub const LAYER_WALL_CUT: &str = "WALL-CUT";
pub const LAYER_HATCH_CUT: &str = "HATCH-CUT";
pub const LAYER_COL: &str = "COL";
pub const LAYER_DIM: &str = "DIM";
pub const LAYER_FRAME: &str = "FRAME";
pub const LAYER_TITLE: &str = "TITLE";

/// The dash-dot line type of axes: lengths in model millimetres at 1:50.
pub const LINETYPE_AXIS: &str = "SKT_DASHDOT";
pub const LINETYPE_AXIS_PATTERN: [f64; 4] = [600.0, -150.0, 0.0, -150.0];

/// The text style of sheets: TrueType Tahoma, which has Latin, Cyrillic and Thai, so a CAD
/// program on Windows shows every language of the sheets; SikkatuCAD writes its wall sheets
/// with the same font and draws Thai with its embedded Noto Sans Thai.
pub const TEXT_STYLE: &str = "SKT";
pub const TEXT_FONT_FILE: &str = "tahoma.ttf";
pub const TEXT_FONT: &str = "Tahoma";

/// The dimension style: whole millimetres, 2.5 mm text and arrows on paper, times the scale.
pub const DIM_STYLE: &str = "SKT_DIM";

/// The block of a column mark and where it is inserted.
pub const BLOCK_COL_MARK: &str = "COL_MARK";
pub const COL_MARK_AT: [(f64, f64); 2] = [(6000.0, 0.0), (6000.0, 4000.0)];

/// The application of the link to the model (rule 9) and a GlobalId written on a wall.
pub const APP_SKT: &str = "SKT";
pub const WALL_GUID: &str = "guid:0YvctVUKr0kugbFTf53O9L";

/// The paper layout and its viewport.
pub const LAYOUT_A3: &str = "A3";
pub const A3_MM: (f64, f64) = (420.0, 297.0);

/// The A3 frame in model space at 1:50: 21 000 x 14 850 mm from this corner.
pub const FRAME_CORNER: (f64, f64) = (-2500.0, -3500.0);

/// The linear dimension: from the start to the end of the wall line.
pub const DIM_FROM: (f64, f64) = (0.0, 0.0);
pub const DIM_TO: (f64, f64) = (6000.0, 0.0);

pub const TEXT_COLUMN: &str = "\u{41a}\u{43e}\u{43b}\u{43e}\u{43d}\u{43d}\u{430} \u{41a}-1";
pub const TEXT_BEDROOM: &str =
    "\u{421}\u{43f}\u{430}\u{43b}\u{44c}\u{43d}\u{44f} 12,5 \u{43c}\u{b2}";
/// "Bedroom 12.5 sq. m" in Thai: the sheets of a house in Thailand carry Thai words.
pub const TEXT_THAI: &str =
    "\u{e2b}\u{e49}\u{e2d}\u{e07}\u{e19}\u{e2d}\u{e19} 12.5 \u{e15}\u{e23}.\u{e21}.";
pub const TEXT_SHEET_TITLE: &str = "\u{41b}\u{438}\u{441}\u{442} 1. \u{41f}\u{43b}\u{430}\u{43d}. \u{41c}\u{430}\u{441}\u{448}\u{442}\u{430}\u{431} 1:50";
pub const TEXT_PAPER: &str =
    "\u{41b}\u{438}\u{441}\u{442} \u{410}3, \u{431}\u{443}\u{43c}\u{430}\u{433}\u{430}, 1:50";

/// The table of marks: a header and two rows, Cyrillic in every column.
pub const TABLE_CELLS: [[&str; 3]; 3] = [
    [
        "\u{41c}\u{430}\u{440}\u{43a}\u{430}",
        "\u{421}\u{435}\u{447}\u{435}\u{43d}\u{438}\u{435}, \u{43c}\u{43c}",
        "\u{411}\u{435}\u{442}\u{43e}\u{43d}",
    ],
    ["\u{41a}-1", "400\u{d7}400", "B25"],
    ["\u{411}-1", "300\u{d7}600", "B25"],
];

fn v3(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vector2> {
    vec![
        Vector2::new(x0, y0),
        Vector2::new(x1, y0),
        Vector2::new(x1, y1),
        Vector2::new(x0, y1),
    ]
}

fn closed_polyline(points: &[Vector2], layer: &str) -> LwPolyline {
    let mut pl = LwPolyline::new();
    for p in points {
        pl.vertices.push(LwVertex::from_coords(p.x, p.y));
    }
    pl.is_closed = true;
    pl.common.layer = layer.to_string();
    pl
}

fn add_layer(doc: &mut CadDocument, name: &str, color: Color, line_type: &str) {
    let mut layer = Layer::new(name);
    layer.color = color;
    if !line_type.is_empty() {
        layer.line_type = line_type.to_string();
    }
    doc.layers.add(layer).expect("add layer");
}

fn text(value: &str, at: Vector3, paper_height: f64, layer: &str) -> EntityType {
    let mut t = Text::with_value(value, at).with_height(paper_height * SCALE);
    t.style = TEXT_STYLE.to_string();
    t.common.layer = layer.to_string();
    EntityType::Text(t)
}

/// The tables of the sheet: line type, text and dimension styles, layers, application.
fn add_tables(doc: &mut CadDocument) {
    let mut lt = LineType::new(LINETYPE_AXIS);
    lt.description = "Axis __ . __ . (1:50)".to_string();
    for len in LINETYPE_AXIS_PATTERN {
        lt.add_element(if len < 0.0 {
            LineTypeElement::space(len)
        } else {
            LineTypeElement::dash(len)
        });
    }
    // `add_element` leaves the total at 0; a writer sets it itself (code 40).
    lt.pattern_length = LINETYPE_AXIS_PATTERN.iter().map(|l| l.abs()).sum();
    doc.line_types.add(lt).expect("add line type");

    let mut style = TextStyle::new(TEXT_STYLE);
    style.font_file = TEXT_FONT_FILE.to_string();
    style.true_type_font = TEXT_FONT.to_string();
    doc.text_styles.add(style).expect("add text style");

    let mut dim = DimStyle::new(DIM_STYLE);
    dim.dimtxt = 2.5;
    dim.dimasz = 2.5;
    dim.dimexo = 1.25;
    dim.dimexe = 1.25;
    dim.dimgap = 0.625;
    dim.dimscale = SCALE;
    dim.dimdec = 0;
    dim.dimzin = 8;
    dim.dimtxsty = TEXT_STYLE.to_string();
    doc.dim_styles.add(dim).expect("add dimension style");

    add_layer(doc, LAYER_WALLS, Color::RED, "");
    add_layer(doc, LAYER_TEXT, Color::WHITE, "");
    add_layer(doc, LAYER_AXIS, Color::MAGENTA, LINETYPE_AXIS);
    add_layer(doc, LAYER_WALL_CUT, Color::GRAY, "");
    add_layer(doc, LAYER_HATCH_CUT, Color::LIGHT_GRAY, "");
    add_layer(doc, LAYER_COL, Color::YELLOW, "");
    add_layer(doc, LAYER_DIM, Color::GREEN, "");
    add_layer(doc, LAYER_FRAME, Color::WHITE, "");
    add_layer(doc, LAYER_TITLE, Color::WHITE, "");

    doc.app_ids
        .add(AppId::new(APP_SKT))
        .expect("add application SKT");
}

/// The block `COL_MARK` (a 400 mm square with its two diagonals) and two inserts of it.
fn add_column_marks(doc: &mut CadDocument) {
    let mut block = BlockRecord::new(BLOCK_COL_MARK);
    block.handle = doc.allocate_handle();
    let owner = block.handle;
    block.block_entity_handle = doc.allocate_handle();
    block.block_end_handle = doc.allocate_handle();
    doc.block_records.add(block).expect("add block");
    let mut square = closed_polyline(&rect(-200.0, -200.0, 200.0, 200.0), "0");
    square.common.owner_handle = owner;
    doc.add_entity(EntityType::LwPolyline(square))
        .expect("block square");
    for (a, b) in [
        ((-200.0, -200.0), (200.0, 200.0)),
        ((-200.0, 200.0), (200.0, -200.0)),
    ] {
        let mut l = Line::from_coords(a.0, a.1, 0.0, b.0, b.1, 0.0);
        l.common.owner_handle = owner;
        l.common.layer = "0".to_string();
        doc.add_entity(EntityType::Line(l)).expect("block diagonal");
    }
    for (i, (x, y)) in COL_MARK_AT.iter().enumerate() {
        let mut ins = Insert::new(BLOCK_COL_MARK, v3(*x, *y));
        if i == 1 {
            ins = ins.with_rotation(std::f64::consts::FRAC_PI_4);
        }
        ins.common.layer = LAYER_COL.to_string();
        doc.add_entity(EntityType::Insert(ins)).expect("insert");
    }
}

/// Two hatches: the column section filled solid, the wall section with ANSI31.
fn add_hatches(doc: &mut CadDocument) {
    let mut solid = Hatch::solid();
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        rect(5800.0, -200.0, 6200.0, 200.0),
        true,
    )));
    solid.add_path(path);
    solid.common.layer = LAYER_HATCH_CUT.to_string();
    doc.add_entity(EntityType::Hatch(Box::new(solid)))
        .expect("solid hatch");

    // ANSI31: lines at 45 degrees, 3.175 mm apart on paper; the pattern data in the
    // file is already scaled (by 25 here, 79.4 mm between lines in the model).
    let mut pattern = Hatch::solid();
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        rect(0.0, -200.0, 5800.0, 0.0),
        true,
    )));
    pattern.add_path(path);
    pattern.is_solid = false;
    pattern.pattern.name = "ANSI31".to_string();
    pattern.pattern_scale = 25.0;
    let step = 3.175 * 25.0 / std::f64::consts::SQRT_2;
    pattern.pattern.add_line(HatchPatternLine {
        angle: std::f64::consts::FRAC_PI_4,
        base_point: Vector2::new(0.0, 0.0),
        offset: Vector2::new(-step, step),
        dash_lengths: vec![],
    });
    pattern.common.layer = LAYER_WALL_CUT.to_string();
    doc.add_entity(EntityType::Hatch(Box::new(pattern)))
        .expect("pattern hatch");
}

/// The sheet in model space at 1:1, with its frame and title at 1:50.
fn add_model_space(doc: &mut CadDocument) {
    let mut line = Line::from_coords(DIM_FROM.0, DIM_FROM.1, 0., DIM_TO.0, DIM_TO.1, 0.);
    line.common.layer = LAYER_WALLS.to_string();
    doc.add_entity(EntityType::Line(line)).expect("line");

    let mut arc = Arc::from_center_radius_angles(v3(3000., 2000.), 1000., 0., 180.);
    arc.common.layer = LAYER_WALLS.to_string();
    doc.add_entity(EntityType::Arc(arc)).expect("arc");

    let mut circle = Circle::from_center_radius(v3(9000., 0.), 500.);
    circle.common.layer = LAYER_WALLS.to_string();
    doc.add_entity(EntityType::Circle(circle)).expect("circle");

    // The room outline carries the link to its element in the model (rule 9).
    let mut room = closed_polyline(&rect(0., 4000., 6000., 8000.), LAYER_WALLS);
    let mut link = ExtendedDataRecord::new(APP_SKT);
    link.add_value(XDataValue::String(WALL_GUID.to_string()));
    room.common.extended_data.add_record(link);
    doc.add_entity(EntityType::LwPolyline(room))
        .expect("lwpolyline");

    let mut axis = Line::from_coords(-1500., -1500., 0., 10500., -1500., 0.);
    axis.common.layer = LAYER_AXIS.to_string();
    doc.add_entity(EntityType::Line(axis)).expect("axis");

    doc.add_entity(text(TEXT_COLUMN, v3(0., 9500.), 6.0, LAYER_TEXT))
        .expect("text");
    let mut m = MText::with_value(TEXT_BEDROOM, v3(4000., 9500.));
    m.height = 6.0 * SCALE;
    m.style = TEXT_STYLE.to_string();
    m.common.layer = LAYER_TEXT.to_string();
    doc.add_entity(EntityType::MText(Box::new(m)))
        .expect("mtext");
    doc.add_entity(text(TEXT_THAI, v3(4000., 8700.), 6.0, LAYER_TEXT))
        .expect("thai text");

    add_hatches(doc);

    let mut d = DimensionLinear::new(v3(DIM_FROM.0, DIM_FROM.1), v3(DIM_TO.0, DIM_TO.1));
    d.definition_point = v3(DIM_TO.0, -1000.);
    d.base.style_name = DIM_STYLE.to_string();
    d.base.common.layer = LAYER_DIM.to_string();
    doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
        .expect("dimension");

    add_column_marks(doc);

    let mut table = Table::new(v3(11000., 8000.), 3, 3);
    for column in &mut table.columns {
        column.width = 2000.;
    }
    for row in &mut table.rows {
        row.height = 600.;
    }
    // `acadrust` writes no text height into the cells of a TABLE entity (only into
    // the TABLECONTENT object), so readers fall back to 0.25 and 0.18: the strings survive, the
    // table is unreadable on a sheet. Schedules are drawn with lines and TEXT instead.
    for (r, cells) in TABLE_CELLS.iter().enumerate() {
        for (c, value) in cells.iter().enumerate() {
            table.rows[r].cells[c] = TableCell::text(value);
        }
    }
    table.common.layer = LAYER_TEXT.to_string();
    doc.add_entity(EntityType::Table(Box::new(table)))
        .expect("table");

    let (x0, y0) = FRAME_CORNER;
    let (w, h) = (A3_MM.0 * SCALE, A3_MM.1 * SCALE);
    doc.add_entity(EntityType::LwPolyline(closed_polyline(
        &rect(x0, y0, x0 + w, y0 + h),
        LAYER_FRAME,
    )))
    .expect("frame");
    doc.add_entity(text(
        TEXT_SHEET_TITLE,
        v3(x0 + w - 7500., y0 + 500.),
        5.0,
        LAYER_TITLE,
    ))
    .expect("title");
}

/// The paper layout `A3`: the whole sheet, a viewport at 1:50 onto the model frame and
/// one line of text on paper.
fn add_layout(doc: &mut CadDocument) {
    // `add_layout` makes the overall paper viewport (id 1) itself.
    doc.add_layout(LAYOUT_A3).expect("add layout");
    let (pw, ph) = A3_MM;
    let (x0, y0) = FRAME_CORNER;
    let mut vp = Viewport::with_size(v3(pw / 2., ph / 2.), pw, ph);
    vp.id = 2;
    vp.view_target = v3(x0 + pw * SCALE / 2., y0 + ph * SCALE / 2.);
    vp.set_scale(1.0 / SCALE);
    vp.lock();
    vp.common.layer = LAYER_FRAME.to_string();
    doc.add_entity_to_layout(EntityType::Viewport(Box::new(vp)), LAYOUT_A3)
        .expect("viewport 1:50");
    let mut t = Text::with_value(TEXT_PAPER, v3(10., ph - 10.)).with_height(3.5);
    t.style = TEXT_STYLE.to_string();
    t.common.layer = LAYER_TITLE.to_string();
    doc.add_entity_to_layout(EntityType::Text(t), LAYOUT_A3)
        .expect("paper text");
}

/// The test sheet: every element of the PR 0.3 list.
pub fn build_probe_doc() -> CadDocument {
    let mut doc = CadDocument::with_version(DxfVersion::AC1027);
    // $INSUNITS = 4, millimetres: without it a program guesses the unit of the sheet.
    doc.header.insertion_units = INSUNITS_MM;
    add_tables(&mut doc);
    add_model_space(&mut doc);
    add_layout(&mut doc);
    doc
}
