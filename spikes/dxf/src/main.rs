// SPDX-License-Identifier: AGPL-3.0-or-later
// Probe S-DXF (PR 0.3): AC1027 write+read with Cyrillic Text/MText, Line, Arc,
// Circle, LwPolyline; verbatim counts and strings after read-back.
use acadrust::document::CadDocument;
use acadrust::entities::{Arc, Circle, EntityType, Line, LwPolyline, LwVertex, MText, Text};
use acadrust::types::{Color, DxfVersion, Vector3};
use std::collections::BTreeMap;

fn main() {
    std::fs::create_dir_all("out").ok();
    let mut doc = CadDocument::with_version(DxfVersion::AC1027);

    // Layers with colors (attached to entities via common.layer below).
    let mut wall_layer = acadrust::tables::Layer::new("SKT_WALLS");
    wall_layer.color = Color::RED;
    let _ = wall_layer;
    let mut txt_layer = acadrust::tables::Layer::new("SKT_TEXT");
    txt_layer.color = Color::WHITE;
    let _ = txt_layer;

    let line = Line::from_coords(0., 0., 0., 6000., 0., 0.);
    doc.add_entity(EntityType::Line(line)).expect("line");

    let arc = Arc::from_center_radius_angles(Vector3::new(3000., 2000., 0.), 1000., 0., 180.);
    doc.add_entity(EntityType::Arc(arc)).expect("arc");

    let circle = Circle::from_center_radius(Vector3::new(9000., 0., 0.), 500.);
    doc.add_entity(EntityType::Circle(circle)).expect("circle");

    let mut pl = LwPolyline::new();
    pl.vertices.push(LwVertex::from_coords(0., 4000.));
    pl.vertices.push(LwVertex::from_coords(6000., 4000.));
    pl.vertices.push(LwVertex::from_coords(6000., 8000.));
    pl.vertices.push(LwVertex::from_coords(0., 8000.));
    pl.is_closed = true;
    doc.add_entity(EntityType::LwPolyline(pl)).expect("lwpolyline");

    let text = Text::with_value("Колонна К-1", Vector3::new(0., 12000., 0.)).with_height(300.);
    doc.add_entity(EntityType::Text(text)).expect("text");

    let mut mtext = MText::with_value("Спальня 12,5 м²", Vector3::new(4000., 12000., 0.));
    mtext.height = 300.;
    doc.add_entity(EntityType::MText(mtext)).expect("mtext");

    acadrust::DxfWriter::new(&doc).write_to_file("out/probe.dxf").expect("write");

    let rb = acadrust::DxfReader::from_file("out/probe.dxf").expect("open").read().expect("read");
    let mut per_type: BTreeMap<String, usize> = BTreeMap::new();
    let mut strings: Vec<String> = Vec::new();
    for e in rb.entities() {
        let name = format!("{:?}", e);
        let tag = name.split('(').next().unwrap_or("?").trim().to_string();
        *per_type.entry(tag).or_default() += 1;
        if let EntityType::Text(t) = e { strings.push(t.value.clone()); }
        if let EntityType::MText(m) = e { strings.push(m.value.clone()); }
    }
    println!("per_type={:?}", per_type);
    println!("strings={:?}", strings);
}
