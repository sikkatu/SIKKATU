// SPDX-License-Identifier: AGPL-3.0-or-later
//! PR 0.3 acceptance: `cargo test --release` writes the sheet, reads it back with the
//! same crate and compares every element of the list: entity counts per type and layer,
//! all strings (Cyrillic and Thai included), layer colours and the line type, both hatches, the
//! dimension and its measurement, the block and its inserts, the table, the paper layout
//! with its viewport at 1:50, and the link to the model in XDATA.
use acadrust::document::CadDocument;
use acadrust::entities::{BoundaryEdge, Dimension, EntityType};
use acadrust::objects::ObjectType;
use acadrust::types::Color;
use acadrust::xdata::XDataValue;
use s_dxf_probe::*;
use std::collections::BTreeMap;

fn roundtrip() -> CadDocument {
    let doc = build_probe_doc();
    let path = std::env::temp_dir().join(format!(
        "s-dxf-probe-{}-{:?}.dxf",
        std::process::id(),
        std::thread::current().id()
    ));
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

fn type_name(e: &EntityType) -> String {
    format!("{e:?}")
        .split('(')
        .next()
        .unwrap_or("?")
        .trim()
        .to_string()
}

fn counts<'a>(entities: impl Iterator<Item = &'a EntityType>) -> BTreeMap<String, usize> {
    let mut per_type = BTreeMap::new();
    for e in entities {
        *per_type.entry(type_name(e)).or_default() += 1;
    }
    per_type
}

fn map(pairs: &[(&str, usize)]) -> BTreeMap<String, usize> {
    pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

/// The entities of the paper layout `A3`, found through its layout object.
fn layout_entities<'a>(doc: &'a CadDocument, name: &str) -> Vec<&'a EntityType> {
    let block = doc
        .objects
        .values()
        .find_map(|o| match o {
            ObjectType::Layout(l) if l.name == name => Some(l.block_record),
            _ => None,
        })
        .unwrap_or_else(|| panic!("layout {name} not found"));
    let record = doc
        .block_records
        .iter()
        .find(|b| b.handle == block)
        .expect("block record of the layout");
    doc.entities_in_block(&record.name).collect()
}

#[test]
fn counts_by_type_survive_roundtrip() {
    let back = roundtrip();
    assert_eq!(
        counts(back.model_space_entities()),
        map(&[
            ("Arc", 1),
            ("Circle", 1),
            ("Dimension", 1),
            ("Hatch", 2),
            ("Insert", 2),
            ("Line", 2),
            ("LwPolyline", 2),
            ("MText", 1),
            ("Table", 1),
            ("Text", 3),
        ])
    );
}

#[test]
fn entities_stay_on_their_layers() {
    let back = roundtrip();
    let mut per_layer: BTreeMap<String, usize> = BTreeMap::new();
    for e in back.model_space_entities() {
        *per_layer.entry(e.common().layer.clone()).or_default() += 1;
    }
    assert_eq!(
        per_layer,
        map(&[
            (LAYER_AXIS, 1),
            (LAYER_COL, 2),
            (LAYER_DIM, 1),
            (LAYER_FRAME, 1),
            (LAYER_HATCH_CUT, 1),
            (LAYER_TEXT, 4),
            (LAYER_TITLE, 1),
            (LAYER_WALL_CUT, 1),
            (LAYER_WALLS, 4),
        ])
    );
}

#[test]
fn cyrillic_and_thai_strings_are_identical() {
    let back = roundtrip();
    let mut strings: Vec<String> = back
        .model_space_entities()
        .filter_map(|e| match e {
            EntityType::Text(t) => Some(t.value.clone()),
            EntityType::MText(m) => Some(m.value.clone()),
            _ => None,
        })
        .collect();
    strings.sort();
    let mut expected = vec![
        TEXT_COLUMN.to_string(),
        TEXT_BEDROOM.to_string(),
        TEXT_SHEET_TITLE.to_string(),
        TEXT_THAI.to_string(),
    ];
    expected.sort();
    assert_eq!(strings, expected);
    for e in back.model_space_entities() {
        if let EntityType::Text(t) = e {
            assert_eq!(t.style, TEXT_STYLE, "text {:?} keeps its style", t.value);
        }
    }
    let style = back.text_styles.get(TEXT_STYLE).expect("text style SKT");
    // The file of the font is what a CAD program takes; `acadrust` does not keep the
    // TrueType face name (written as XDATA of ACAD by AutoCAD), so it is not compared.
    assert_eq!(style.font_file, TEXT_FONT_FILE);
}

#[test]
fn the_unit_is_millimetres() {
    assert_eq!(roundtrip().header.insertion_units, INSUNITS_MM);
}

#[test]
fn layer_colors_survive_roundtrip() {
    let back = roundtrip();
    for (name, color) in [
        (LAYER_WALLS, Color::RED),
        (LAYER_TEXT, Color::WHITE),
        (LAYER_AXIS, Color::MAGENTA),
        (LAYER_COL, Color::YELLOW),
        (LAYER_DIM, Color::GREEN),
    ] {
        let layer = back
            .layers
            .get(name)
            .unwrap_or_else(|| panic!("layer {name} must exist"));
        assert!(
            layer.color == color,
            "{name} keeps {color:?}, got {:?}",
            layer.color
        );
    }
}

#[test]
fn layer_has_linetype() {
    let back = roundtrip();
    let axis = back.layers.get(LAYER_AXIS).expect("layer AXIS");
    assert_eq!(axis.line_type, LINETYPE_AXIS);
    let lt = back
        .line_types
        .get(LINETYPE_AXIS)
        .expect("line type of the axes");
    let lengths: Vec<f64> = lt.elements.iter().map(|e| e.length).collect();
    assert_eq!(lengths, LINETYPE_AXIS_PATTERN.to_vec());
    let total: f64 = LINETYPE_AXIS_PATTERN.iter().map(|l| l.abs()).sum();
    assert!((lt.pattern_length - total).abs() < 1e-9, "{lt:?}");
}

#[test]
fn hatch_pattern_and_solid() {
    let back = roundtrip();
    let hatches: Vec<_> = back
        .model_space_entities()
        .filter_map(|e| match e {
            EntityType::Hatch(h) => Some(h),
            _ => None,
        })
        .collect();
    assert_eq!(hatches.len(), 2);
    let solid = hatches.iter().find(|h| h.is_solid).expect("a solid hatch");
    assert_eq!(solid.common.layer, LAYER_HATCH_CUT);
    let pattern = hatches.iter().find(|h| !h.is_solid).expect("a pattern");
    assert_eq!(pattern.common.layer, LAYER_WALL_CUT);
    assert_eq!(pattern.pattern.name, "ANSI31");
    assert_eq!(pattern.pattern.lines.len(), 1);
    let line = &pattern.pattern.lines[0];
    assert!((line.angle - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
    // Squares, so no platform rounding of a root: 79.375 mm between the lines.
    let squared = line.offset.x * line.offset.x + line.offset.y * line.offset.y;
    let want = 3.175 * 25.0;
    assert!((squared - want * want).abs() < 1e-6, "{:?}", line.offset);
    for h in [solid, pattern] {
        assert_eq!(h.paths.len(), 1, "one boundary");
        let vertices = h.paths[0]
            .edges
            .iter()
            .map(|e| match e {
                BoundaryEdge::Polyline(p) => p.vertices.len(),
                _ => 0,
            })
            .sum::<usize>();
        assert_eq!(vertices, 4, "a rectangle boundary");
    }
}

#[test]
fn linear_dimension_value_equals_measured() {
    let back = roundtrip();
    let dims: Vec<_> = back
        .model_space_entities()
        .filter_map(|e| match e {
            EntityType::Dimension(d) => match &**d {
                Dimension::Linear(d) => Some(d),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(dims.len(), 1);
    let d = dims[0];
    // A horizontal dimension: its value is the difference of x.
    assert_eq!(DIM_FROM.1, DIM_TO.1);
    let measured = DIM_TO.0 - DIM_FROM.0;
    assert!((d.measurement() - measured).abs() < 1e-9);
    assert!((d.base.actual_measurement - measured).abs() < 1e-9);
    assert_eq!(d.base.style_name, DIM_STYLE);
    // Rule 3: the text of a dimension is never overridden.
    assert!(
        d.base.text.is_empty() || d.base.text == "<>",
        "{:?}",
        d.base.text
    );
    assert_eq!(d.base.user_text, None);
    let style = back.dim_styles.get(DIM_STYLE).expect("dimension style");
    assert_eq!((style.dimdec, style.dimscale), (0, SCALE));
    assert!((style.dimtxt - 2.5).abs() < 1e-9);
}

#[test]
fn block_and_insert() {
    let back = roundtrip();
    let content = counts(back.entities_in_block(BLOCK_COL_MARK));
    assert_eq!(content, map(&[("Line", 2), ("LwPolyline", 1)]));
    let inserts: Vec<_> = back
        .model_space_entities()
        .filter_map(|e| match e {
            EntityType::Insert(i) => Some(i),
            _ => None,
        })
        .collect();
    assert_eq!(inserts.len(), COL_MARK_AT.len());
    for (ins, (x, y)) in inserts.iter().zip(COL_MARK_AT) {
        assert_eq!(ins.block_name, BLOCK_COL_MARK);
        assert_eq!((ins.insert_point.x, ins.insert_point.y), (x, y));
        assert_eq!(ins.common.layer, LAYER_COL);
    }
    assert!((inserts[1].rotation - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
}

#[test]
fn table_entity() {
    let back = roundtrip();
    let tables: Vec<_> = back
        .model_space_entities()
        .filter_map(|e| match e {
            EntityType::Table(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(tables.len(), 1);
    for (r, row) in TABLE_CELLS.iter().enumerate() {
        for (c, want) in row.iter().enumerate() {
            assert_eq!(tables[0].cell_text(r, c), Some(*want), "cell {r},{c}");
        }
    }
}

#[test]
fn layout_with_viewport_scale_1_to_50() {
    let back = roundtrip();
    let on_paper = layout_entities(&back, LAYOUT_A3);
    let mut ids: Vec<i16> = on_paper
        .iter()
        .filter_map(|e| match e {
            EntityType::Viewport(v) => Some(v.id),
            _ => None,
        })
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, [1, 2], "the overall viewport and the one at 1:50");
    let viewport = on_paper
        .iter()
        .find_map(|e| match e {
            EntityType::Viewport(v) if v.id == 2 => Some(v),
            _ => None,
        })
        .expect("the viewport of layout A3");
    assert!(
        (viewport.scale() - 1.0 / SCALE).abs() < 1e-12,
        "scale {}",
        viewport.scale()
    );
    let (x0, y0) = FRAME_CORNER;
    assert_eq!(
        (viewport.view_target.x, viewport.view_target.y),
        (x0 + A3_MM.0 * SCALE / 2., y0 + A3_MM.1 * SCALE / 2.)
    );
    let paper_text: Vec<_> = on_paper
        .iter()
        .filter_map(|e| match e {
            EntityType::Text(t) => Some(t.value.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(paper_text, [TEXT_PAPER]);
}

#[test]
fn xdata_links_an_entity_to_the_model() {
    let back = roundtrip();
    assert!(back.app_ids.contains(APP_SKT), "application SKT");
    let linked: Vec<_> = back
        .model_space_entities()
        .filter_map(|e| e.common().extended_data.get_record(APP_SKT))
        .collect();
    assert_eq!(linked.len(), 1);
    assert_eq!(
        linked[0].values,
        [XDataValue::String(WALL_GUID.to_string())]
    );
}
