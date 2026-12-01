// SPDX-License-Identifier: AGPL-3.0-or-later
// Печатает число объектов по типам и строки после записи и чтения `out/probe.dxf`.
use s_dxf_probe::build_probe_doc;
use std::collections::BTreeMap;

fn main() {
    std::fs::create_dir_all("out").expect("out/");
    let doc = build_probe_doc();
    acadrust::DxfWriter::new(&doc)
        .write_to_file("out/probe.dxf")
        .expect("запись");
    let back = acadrust::DxfReader::from_file("out/probe.dxf")
        .expect("открытие")
        .read()
        .expect("чтение");
    let mut per_type: BTreeMap<String, usize> = BTreeMap::new();
    for e in back.entities() {
        let name = format!("{e:?}");
        let tag = name.split('(').next().unwrap_or("?").trim().to_string();
        *per_type.entry(tag).or_default() += 1;
    }
    println!("per_type={per_type:?}");
    println!(
        "layers={:?}",
        back.layers
            .iter()
            .map(|l| l.name.clone())
            .collect::<Vec<_>>()
    );
}
