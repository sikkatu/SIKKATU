// SPDX-License-Identifier: AGPL-3.0-or-later
//! Приёмка PR 0.3: `cargo test --release` пишет лист, читает обратно и сверяет всё.
use acadrust::entities::EntityType;
use s_dxf_probe::*;
use std::collections::BTreeMap;

fn roundtrip() -> acadrust::document::CadDocument {
    let doc = build_probe_doc();
    let path = std::env::temp_dir().join(format!("s-dxf-probe-{}.dxf", std::process::id()));
    acadrust::DxfWriter::new(&doc)
        .write_to_file(&path)
        .expect("запись");
    let back = acadrust::DxfReader::from_file(&path)
        .expect("открытие")
        .read()
        .expect("чтение");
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
            "слоя {want} нет в файле: {layers:?}"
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

// Остальные элементы PR 0.3. Каждый тест снимается с `#[ignore]` вместе с кодом в
// `build_probe_doc` (или в отдельной функции): тест читает файл обратно и сверяет число
// объектов этого типа, слой и ключевые поля. Подсказки по API `acadrust` 0.5.5 — рядом.

#[test]
#[ignore = "PR 0.3: не сделано — тип линии слоя"]
fn layer_has_linetype() {
    // Слою: `layer.line_type = "DASHED".into()`; сам тип добавить в `doc.line_types`
    // (`acadrust::tables::LineType::new("DASHED")` + элементы штриха) до добавления слоя.
    todo!()
}

#[test]
#[ignore = "PR 0.3: не сделано — Hatch (узор и заливка)"]
fn hatch_pattern_and_solid() {
    // `acadrust::entities::Hatch` (src/entities/hatch.rs): `HatchPattern::solid()` для заливки,
    // `HatchPattern::new("ANSI31")` + `add_line` для узора; контур — `BoundaryPath::add_edge`.
    todo!()
}

#[test]
#[ignore = "PR 0.3: не сделано — линейный размер (Dimension)"]
fn linear_dimension_value_equals_measured() {
    // `acadrust::entities::dimension` (линейный размер от двух точек); сверить прочитанное
    // измеренное значение с расстоянием между точками (в мм), а не только факт наличия.
    todo!()
}

#[test]
#[ignore = "PR 0.3: не сделано — блок и Insert"]
fn block_and_insert() {
    // `Insert::new("ИМЯ_БЛОКА", Vector3)` (src/entities/insert.rs); блок — через
    // `doc.block_records` и сущности блока. Проверить, что Insert после чтения ссылается на блок.
    todo!()
}

#[test]
#[ignore = "PR 0.3: не сделано — Table"]
fn table_entity() {
    // `acadrust::entities::Table` (src/entities/table.rs): ячейки с кириллицей; сверить строки.
    todo!()
}

#[test]
#[ignore = "PR 0.3: не сделано — лист (layout) с видовым экраном 1:50"]
fn layout_with_viewport_scale_1_to_50() {
    // `doc.add_layout("A3")`, затем `doc.add_entity_to_layout(EntityType::Viewport(vp), "A3")`;
    // `Viewport::with_size(center, width, height)` (src/entities/viewport.rs) и масштаб 1:50.
    // Проверить после чтения: лист есть, видовой экран на нём, масштаб равен 1:50.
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
