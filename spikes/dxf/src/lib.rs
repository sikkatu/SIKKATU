// SPDX-License-Identifier: AGPL-3.0-or-later
//! S-DXF probe (PR 0.3): DXF write and read back through `acadrust` 0.5.5
//! (version AC1027).
//! `build_probe_doc` builds a test sheet; tests in `tests/roundtrip.rs` write it
//! to disk, read it back and compare entity counts per type, layers and strings.
use acadrust::document::CadDocument;
use acadrust::entities::{Arc, Circle, EntityType, Line, LwPolyline, LwVertex, MText, Text};
use acadrust::tables::Layer;
use acadrust::types::{Color, DxfVersion, Vector3};

pub const LAYER_WALLS: &str = "SKT_WALLS";
pub const LAYER_TEXT: &str = "SKT_TEXT";
pub const TEXT_COLUMN: &str = "\u{41a}\u{43e}\u{43b}\u{43e}\u{43d}\u{43d}\u{430} \u{41a}-1";
pub const TEXT_BEDROOM: &str = "\u{421}\u{43f}\u{430}\u{43b}\u{44c}\u{43d}\u{44f} 12,5 \u{43c}\u{b2}";

/// Test sheet: layers, `Line`, `Arc`, `Circle`, `LwPolyline`, `Text`, `MText`.
/// The remaining PR 0.3 elements (`Hatch`, `Dimension`, block and `Insert`, `Table`,
/// a layout with viewport, layer line type) go here one by one, each with its own test.
pub fn build_probe_doc() -> CadDocument {
    let mut doc = CadDocument::with_version(DxfVersion::AC1027);

    let mut walls = Layer::new(LAYER_WALLS);
    walls.color = Color::RED;
    doc.layers.add(walls).expect("add layer SKT_WALLS");
    let mut text = Layer::new(LAYER_TEXT);
    text.color = Color::WHITE;
    doc.layers.add(text).expect("add layer SKT_TEXT");

    let mut line = Line::from_coords(0., 0., 0., 6000., 0., 0.);
    line.common.layer = LAYER_WALLS.to_string();
    doc.add_entity(EntityType::Line(line)).expect("line");

    let mut arc = Arc::from_center_radius_angles(Vector3::new(3000., 2000., 0.), 1000., 0., 180.);
    arc.common.layer = LAYER_WALLS.to_string();
    doc.add_entity(EntityType::Arc(arc)).expect("arc");

    let mut circle = Circle::from_center_radius(Vector3::new(9000., 0., 0.), 500.);
    circle.common.layer = LAYER_WALLS.to_string();
    doc.add_entity(EntityType::Circle(circle)).expect("circle");

    let mut pl = LwPolyline::new();
    pl.vertices.push(LwVertex::from_coords(0., 4000.));
    pl.vertices.push(LwVertex::from_coords(6000., 4000.));
    pl.vertices.push(LwVertex::from_coords(6000., 8000.));
    pl.vertices.push(LwVertex::from_coords(0., 8000.));
    pl.is_closed = true;
    pl.common.layer = LAYER_WALLS.to_string();
    doc.add_entity(EntityType::LwPolyline(pl))
        .expect("lwpolyline");

    let mut t = Text::with_value(TEXT_COLUMN, Vector3::new(0., 12000., 0.)).with_height(300.);
    t.common.layer = LAYER_TEXT.to_string();
    doc.add_entity(EntityType::Text(t)).expect("text");

    let mut m = MText::with_value(TEXT_BEDROOM, Vector3::new(4000., 12000., 0.));
    m.height = 300.;
    m.common.layer = LAYER_TEXT.to_string();
    doc.add_entity(EntityType::MText(m)).expect("mtext");

    doc
}
