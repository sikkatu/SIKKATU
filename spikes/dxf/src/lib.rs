// SPDX-License-Identifier: AGPL-3.0-or-later
//! Проба S-DXF (PR 0.3): запись и чтение DXF через `acadrust` 0.5.5 (версия AC1027).
//! `build_probe_doc` собирает тестовый лист; тесты в `tests/roundtrip.rs` пишут его
//! на диск, читают обратно и сверяют число объектов по типам, слои и все строки.
use acadrust::document::CadDocument;
use acadrust::entities::{Arc, Circle, EntityType, Line, LwPolyline, LwVertex, MText, Text};
use acadrust::tables::Layer;
use acadrust::types::{Color, DxfVersion, Vector3};

pub const LAYER_WALLS: &str = "SKT_WALLS";
pub const LAYER_TEXT: &str = "SKT_TEXT";
pub const TEXT_COLUMN: &str = "Колонна К-1";
pub const TEXT_BEDROOM: &str = "Спальня 12,5 м²";

/// Тестовый лист: слои, `Line`, `Arc`, `Circle`, `LwPolyline`, `Text`, `MText`.
/// Остальные элементы PR 0.3 (`Hatch`, `Dimension`, блок и `Insert`, `Table`, лист с
/// видовым экраном, тип линии слоя) добавляются сюда же — по одному, каждый со своим тестом.
pub fn build_probe_doc() -> CadDocument {
    let mut doc = CadDocument::with_version(DxfVersion::AC1027);

    // Слой надо ДОБАВИТЬ в таблицу документа: `Layer::new` сам ничего не регистрирует.
    let mut walls = Layer::new(LAYER_WALLS);
    walls.color = Color::RED;
    doc.layers.add(walls).expect("слой SKT_WALLS");
    let mut text = Layer::new(LAYER_TEXT);
    text.color = Color::WHITE;
    doc.layers.add(text).expect("слой SKT_TEXT");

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
