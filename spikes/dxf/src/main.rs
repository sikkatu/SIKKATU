// SPDX-License-Identifier: AGPL-3.0-or-later
// Writes `out/probe.dxf`, reads it back and prints what is where: model space per type and
// layer, the block `COL_MARK`, the paper layout `A3`, the tables of the file.
use acadrust::document::CadDocument;
use acadrust::entities::EntityType;
use acadrust::objects::ObjectType;
use s_dxf_probe::{build_probe_doc, BLOCK_COL_MARK, LAYOUT_A3};
use std::collections::BTreeMap;

fn type_name(e: &EntityType) -> String {
    format!("{e:?}")
        .split('(')
        .next()
        .unwrap_or("?")
        .trim()
        .to_string()
}

fn per_type<'a>(entities: impl Iterator<Item = &'a EntityType>) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for e in entities {
        *m.entry(type_name(e)).or_default() += 1;
    }
    m
}

fn paper(doc: &CadDocument) -> BTreeMap<String, usize> {
    let handle = doc.objects.values().find_map(|o| match o {
        ObjectType::Layout(l) if l.name == LAYOUT_A3 => Some(l.block_record),
        _ => None,
    });
    let name = doc
        .block_records
        .iter()
        .find(|b| Some(b.handle) == handle)
        .map(|b| b.name.clone())
        .unwrap_or_default();
    per_type(doc.entities_in_block(&name))
}

fn main() {
    std::fs::create_dir_all("out").expect("out/");
    acadrust::DxfWriter::new(&build_probe_doc())
        .write_to_file("out/probe.dxf")
        .expect("write");
    let back = acadrust::DxfReader::from_file("out/probe.dxf")
        .expect("open")
        .read()
        .expect("read");
    let mut per_layer: BTreeMap<String, usize> = BTreeMap::new();
    for e in back.model_space_entities() {
        *per_layer.entry(e.common().layer.clone()).or_default() += 1;
    }
    println!("model_space={:?}", per_type(back.model_space_entities()));
    println!("model_space_layers={per_layer:?}");
    println!(
        "block_{BLOCK_COL_MARK}={:?}",
        per_type(back.entities_in_block(BLOCK_COL_MARK))
    );
    println!("layout_{LAYOUT_A3}={:?}", paper(&back));
    println!(
        "layers={:?}",
        back.layers
            .iter()
            .map(|l| format!("{}:{}", l.name, l.line_type))
            .collect::<Vec<_>>()
    );
    println!(
        "line_types={:?} text_styles={:?} dim_styles={:?} insunits={}",
        back.line_types
            .iter()
            .map(|l| l.name.clone())
            .collect::<Vec<_>>(),
        back.text_styles
            .iter()
            .map(|s| s.name.clone())
            .collect::<Vec<_>>(),
        back.dim_styles
            .iter()
            .map(|s| s.name.clone())
            .collect::<Vec<_>>(),
        back.header.insertion_units
    );
}
