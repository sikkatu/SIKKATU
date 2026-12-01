// SPDX-License-Identifier: AGPL-3.0-or-later
//! PR 0.3 acceptance: `cargo test --release` writes the sheet, reads it back
//! and compares everything.
use acadrust::entities::EntityType;
use s_dxf_probe::*;
use std::collections::BTreeMap;

fn roundtrip() -> acadrust::document::CadDocument {
    let doc = build_probe_doc();
    let path = std::env::temp_dir().join(format!("s-dxf-probe-{}.dxf", std::process::id()));
    acadrust::DxfWriter::new(&doc)
        .write_to_file(&path)
        .expect("write");
    let back = acadrust::DxfReader::from_file(&path)
        .expect("open")
        .read()
        .expect("read");
    let _ = std::fs::remove_file(&path);
    back
}

#[test]
fn counts_by_type_survive_roundtrip() {
    let back = roundtrip();
    let mut per_type: BTreeMap<String, usize> = BTreeMap::new();
    for e in back.entities() {
        let name = format!("{e:?}");
        *per_type
            .entry(name.split('(').next().unwrap().trim().to_string())
            .or_default() += 1;
    }
    let expected: BTreeMap<String, usize> = [
        ("Arc", 1),
        ("Circle", 1),
        ("Line", 1),
        ("LwPolyline", 1),
        ("MText", 1),
        ("Text", 1),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), *v))
    .collect();
    assert_eq!(per_type, expected);
}

#[test]
fn cyrillic_strings_are_identical() {
    let back = roundtrip();
    let mut strings: Vec<String> = back
        .entities()
        .filter_map(|e| match e {
            EntityType::Text(t) => Some(t.value.clone()),
            EntityType::MText(m) => Some(m.value.clone()),
            _ => None,
        })
        .collect();
    strings.sort();
    let mut expected = vec![TEXT_COLUMN.to_string(), TEXT_BEDROOM.to_string()];
    expected.sort();
    assert_eq!(strings, expected);
}

#[test]
fn layers_with_colors_are_in_the_file_and_used() {
    let back = roundtrip();
    let layers: Vec<String> = back.layers.iter().map(|l| l.name.clone()).collect();
    for want in [LAYER_WALLS, LAYER_TEXT] {
        assert!(
            layers.iter().any(|n| n == want),
            "layer {want} not found in file: {layers:?}"
        );
    }
    let on_walls = back
        .entities()
        .filter(|e| e.common().layer == LAYER_WALLS)
        .count();
    let on_text = back
        .entities()
        .filter(|e| e.common().layer == LAYER_TEXT)
        .count();
    assert_eq!((on_walls, on_text), (4, 2));
}

// Remaining PR 0.3 elements. Each test is un-`#[ignore]`d together with the code
// in `build_probe_doc` (or a helper): the test reads the file back and compares
// this entity type count, layer, and key fields. `acadrust` 0.5.5 API hints below.

#[test]
#[ignore = "PR 0.3: not done - layer line type"]
fn layer_has_linetype() {
    // Layer: `layer.line_type = "DASHED".into()`; the type itself goes to `doc.line_types`
    // (`acadrust::tables::LineType::new("DASHED")` plus dash elements) before adding the layer.
    todo!()
}

#[test]
#[ignore = "PR 0.3: not done - Hatch (pattern and solid)"]
fn hatch_pattern_and_solid() {
    // `acadrust::entities::Hatch` (src/entities/hatch.rs): `HatchPattern::solid()` for solid fill,
    // `HatchPattern::new("ANSI31")` + `add_line` for a pattern; boundary - `BoundaryPath::add_edge`.
    todo!()
}

#[test]
#[ignore = "PR 0.3: not done - linear Dimension"]
fn linear_dimension_value_equals_measured() {
    // `acadrust::entities::dimension` (linear dimension from two points); compare the read
    // measurement with the distance between the points (in mm), not just its presence.
    todo!()
}

#[test]
#[ignore = "PR 0.3: not done - block and Insert"]
fn block_and_insert() {
    // `Insert::new("BLOCK_NAME", Vector3)` (src/entities/insert.rs); the block is defined via
    // `doc.block_records` and block entities. Check that the Insert still references the block
    // after read-back.
    todo!()
}

#[test]
#[ignore = "PR 0.3: not done - Table"]
fn table_entity() {
    // `acadrust::entities::Table` (src/entities/table.rs): cells with non-ASCII text; compare strings.
    todo!()
}

#[test]
#[ignore = "PR 0.3: not done - layout with viewport at 1:50"]
fn layout_with_viewport_scale_1_to_50() {
    // `doc.add_layout("A3")`, then `doc.add_entity_to_layout(EntityType::Viewport(vp), "A3")`;
    // `Viewport::with_size(center, width, height)` (src/entities/viewport.rs) and the 1:50 scale.
    // Check after read-back: the layout exists, the viewport sits on it, scale equals 1:50.
    todo!()
}

#[test]
fn layer_colors_survive_roundtrip() {
    let doc = roundtrip();
    let walls = doc.layers.get("SKT_WALLS").expect("SKT_WALLS layer must exist");
    let text = doc.layers.get("SKT_TEXT").expect("SKT_TEXT layer must exist");
    assert!(
        walls.color == acadrust::types::Color::RED,
        "SKT_WALLS must keep RED after read-back, got {:?}",
        walls.color
    );
    assert!(
        text.color == acadrust::types::Color::WHITE,
        "SKT_TEXT must keep WHITE after read-back, got {:?}",
        text.color
    );
}
