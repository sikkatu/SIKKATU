// SPDX-License-Identifier: AGPL-3.0-or-later
//! The checks of the frame (PR 4.2) on house-a with its frame changed by hand: what holds
//! what, in words and as findings, what stands on a support that is missing, and the
//! frames a person may draw another way than `struct.derive` does.
//!
//! The nodes of house-a: x = 3000, 6000, 9600, 12600, y = 4000, 7600, 11200; the columns
//! `col-1` to `col-12` go along x, line after line, so do the beams of each deck.

use sikkatu_model::{from_json_str, BemId, Code, Issue, Mm, Node, Project};
use sikkatu_verify::{chain, verify, Scope};

fn house_a() -> Project {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/fixtures/house-a/project.json"
    );
    from_json_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The words of the chain as `data/texts_ru.json` has them.
fn words(parts: &[(&str, &str)]) -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/texts_ru.json");
    let texts: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let said = |(key, id): &(&str, &str)| {
        let t = texts["struct_check"][key].as_str().unwrap();
        t.replace("{id}", id).replace("{ids}", id)
    };
    parts.iter().map(said).collect()
}

/// The findings of the checks of the frame.
fn found(p: &Project) -> Vec<Issue> {
    let r = verify(p, Some(Scope::Struct)).unwrap();
    let run = r.checks_run.iter().any(|c| c == "load-path");
    assert!(run, "{:?}", r.issues);
    r.issues
}

fn named(p: &Project, code: Code) -> Vec<String> {
    let mut v: Vec<String> = found(p)
        .iter()
        .filter(|i| i.code == code)
        .flat_map(|i| i.ids.clone())
        .collect();
    v.sort_by_key(|id| sikkatu_model::split_id(id).map(|(a, n)| (a.to_string(), n)));
    v
}

fn without_beams(p: &mut Project, ids: &[&str]) {
    let n = p.structure.beams.len();
    p.structure.beams.retain(|b| !ids.contains(&b.id.as_str()));
    assert_eq!(p.structure.beams.len(), n - ids.len());
}

fn without_columns(p: &mut Project, ids: &[&str]) {
    let gone = |c: &str| ids.contains(&c);
    p.structure.columns.retain(|c| !gone(c.id.as_str()));
    for x in &mut p.structure.piles {
        x.column = x.column.take().filter(|c| !gone(c.as_str()));
    }
}

fn beam<'p>(p: &'p mut Project, id: &str) -> &'p mut sikkatu_model::Beam {
    let mut all = p.structure.beams.iter_mut();
    all.find(|b| b.id.as_str() == id).unwrap()
}

#[test]
fn the_chain_of_supports_in_words() {
    let p = house_a();
    assert_eq!(found(&p), []);
    let col_3 = [
        ("column", "col-3"),
        ("on_cap", "ftg-3"),
        ("on_piles", "pil-5, pil-6, pil-7"),
    ];
    assert_eq!(chain(&p, "col-3").unwrap(), words(&col_3));
    let below = [
        ("on_column", "col-1"),
        ("on_cap", "ftg-1"),
        ("on_piles", "pil-1, pil-2"),
    ];
    let bem_1 = [&[("beam", "bem-1")][..], &below].concat();
    assert_eq!(chain(&p, "bem-1").unwrap(), words(&bem_1));
    let slb_1 = [&[("slab", "slb-1"), ("on_beam", "bem-1")][..], &below].concat();
    assert_eq!(chain(&p, "slb-1").unwrap(), words(&slb_1));
    assert_eq!(chain(&p, "wal-1"), None);
}

/// Only the element without a support of its own is named; what stands on it comes with it.
#[test]
fn what_stands_on_a_missing_support() {
    let mut p = house_a();
    // Column col-1 ends 200 mm over its cap.
    p.structure.columns[0].bottom_z_mm = Mm(-300);
    let issues = found(&p);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(
        (issues[0].code, issues[0].ids.clone()),
        (Code::LoadPathBroken, vec!["col-1".to_string()])
    );
    let data = issues[0].data.as_ref().unwrap();
    assert_eq!(data["chain"], words(&[("column", "col-1")]));
    assert_eq!(
        data["above"],
        serde_json::json!(["bem-1", "bem-10", "bem-18", "bem-27", "slb-1"])
    );
    // A frame that waits for its foundation: its columns end the chains.
    let mut p = house_a();
    p.structure.footings.clear();
    p.structure.piles.clear();
    p.structure.foundation_choice = None;
    assert_eq!(named(&p, Code::LoadPathBroken), Vec::<String>::new());
    assert_eq!(
        chain(&p, "bem-1").unwrap(),
        words(&[("beam", "bem-1"), ("on_column", "col-1")])
    );
}

/// A column gone from the middle: the two lines through its place go on, two spans long.
#[test]
fn beams_go_on_through_a_place_without_a_column() {
    let mut p = house_a();
    without_columns(&mut p, &["col-6"]);
    assert_eq!(named(&p, Code::LoadPathBroken), Vec::<String>::new());
    // With one half of each line gone the other halves end at each other.
    without_beams(&mut p, &["bem-5", "bem-13"]);
    assert_eq!(named(&p, Code::LoadPathBroken), ["bem-4", "bem-12"]);
}

/// An end hangs from its column where a beam no shorter goes on beyond it, and may hold
/// the end of a beam across.
#[test]
fn a_beam_may_hang_from_its_column() {
    let mut p = house_a();
    // No column at the corner (12600, 11200): bem-9 along x hangs from col-11 with bem-8
    // beyond it, bem-17 along y from col-8 with bem-16 beyond it.
    without_columns(&mut p, &["col-12"]);
    assert_eq!(named(&p, Code::LoadPathBroken), Vec::<String>::new());
    // bem-9 may lie on the end of bem-17 as well.
    without_beams(&mut p, &["bem-8"]);
    assert_eq!(named(&p, Code::LoadPathBroken), Vec::<String>::new());
    // With nothing beyond either column the two only hold each other.
    without_beams(&mut p, &["bem-16"]);
    assert_eq!(named(&p, Code::LoadPathBroken), ["bem-9", "bem-17"]);
}

/// Beams that lie only on one another lie on nothing: all of them hang in the air with what is on
/// them (PR 5.4), and that is told once.
#[test]
fn a_ring_of_beams_lies_on_nothing() {
    let mut p = house_a();
    // Without the four inner columns of the west part the beams round slb-1 end at one
    // another, and the slab and the column over them have no ground.
    without_columns(&mut p, &["col-1", "col-2", "col-5", "col-6"]);
    let keep = ["bem-1", "bem-4", "bem-10", "bem-12"];
    p.structure.beams.retain(|b| keep.contains(&b.id.as_str()));
    p.structure.slabs.retain(|s| s.id.as_str() == "slb-1");
    assert_eq!(named(&p, Code::LoadPathBroken), Vec::<String>::new());
    let ids = named(&p, Code::ElementFloating);
    // The stair has lost the floor it goes up to.
    assert_eq!(ids, [keep.as_slice(), &["slb-1", "str-1"]].concat());
}

/// A slab lies on beams along two of its sides, or on three columns; a narrow strip may
/// hang from one beam.
#[test]
fn what_holds_a_slab() {
    let mut p = house_a();
    // slb-1 on bem-4 and bem-12 alone.
    without_beams(&mut p, &["bem-1", "bem-10"]);
    assert_eq!(named(&p, Code::LoadPathBroken), Vec::<String>::new());
    // On one beam: 3000 wide is no strip, but four columns still hold it.
    without_beams(&mut p, &["bem-4"]);
    assert_eq!(named(&p, Code::LoadPathBroken), Vec::<String>::new());
    // On two columns and one beam.
    without_columns(&mut p, &["col-1", "col-5"]);
    without_beams(&mut p, &["bem-11", "bem-18", "bem-21", "bem-27", "bem-28"]);
    assert_eq!(named(&p, Code::LoadPathBroken), ["slb-1"]);
    // 2000 mm of it beside bem-12 may hang.
    let s = &mut p.structure.slabs[0];
    s.contour[0].0 = Mm(4000);
    s.contour[3].0 = Mm(4000);
    assert_eq!(named(&p, Code::LoadPathBroken), Vec::<String>::new());
}

/// A beam at another height than the column reaches, a beam under a pitched roof on the
/// tops of two columns.
#[test]
fn the_heights_count() {
    let mut p = house_a();
    // The roof beam bem-18 raised to 6700 over the heads of its columns at 6200.
    beam(&mut p, "bem-18").top_z_mm = Some(Mm(6700));
    assert_eq!(named(&p, Code::LoadPathBroken), Vec::<String>::new());
    assert_eq!(named(&p, Code::ElementFloating), ["bem-18"]);
    for c in &mut p.structure.columns[..2] {
        c.top_z_mm = Mm(6700);
    }
    assert_eq!(found(&p), []);
    // A column cut under the floor beams: a gap from 2000 to the top of the house.
    p.structure.columns[0].top_z_mm = Mm(2000);
    let gap = found(&p);
    let gap = gap.iter().find(|i| i.code == Code::ColumnGap).unwrap();
    assert_eq!(gap.ids, ["col-1"]);
    let data = gap.data.as_ref().unwrap();
    assert_eq!(
        (&data["from_z_mm"], &data["to_z_mm"]),
        (&2000.into(), &6700.into())
    );
}

/// A column drawn as two of a storey each stands whole; with a gap between them it does
/// not.
#[test]
fn a_column_in_two_parts() {
    let mut p = house_a();
    let mut up = p.structure.columns[5].clone();
    p.structure.columns[5].top_z_mm = Mm(3100);
    up.id = sikkatu_model::ColId::new(13);
    up.bottom_z_mm = Mm(3100);
    p.structure.columns.push(up);
    p.meta.next_id.insert("col".into(), 14);
    assert_eq!(named(&p, Code::ColumnGap), Vec::<String>::new());
    p.structure.columns[12].bottom_z_mm = Mm(3400);
    assert_eq!(named(&p, Code::ColumnGap), ["col-13"]);
}

/// Along each direction two lines of beams go through every deck.
#[test]
fn two_lines_hold_the_house_each_way() {
    let mut p = house_a();
    // Along x the floor keeps the lines 4000 and 7600, the roof 7600 and 11200: one line
    // is on both.
    without_beams(
        &mut p,
        &["bem-7", "bem-8", "bem-9", "bem-18", "bem-19", "bem-20"],
    );
    let issues = found(&p);
    let l = issues.iter().find(|i| i.code == Code::LateralSystemMissing);
    let data = l.unwrap().data.as_ref().unwrap();
    assert_eq!(
        (&data["direction"], &data["lines"]),
        (&"X".into(), &1.into())
    );
    assert!(l.unwrap().message.contains("X"), "{}", l.unwrap().message);
}

/// The frame says which of its inputs changed.
#[test]
fn a_stale_frame_names_what_changed() {
    let mut p = house_a();
    let hash = |v: Result<sikkatu_model::Sha256Hex, serde_json::Error>| v.unwrap();
    p.structure.derived_from = Some(sikkatu_model::StructDerivedFrom {
        arch: hash(sikkatu_model::content_hash(&p.arch)),
        grid: hash(sikkatu_model::content_hash(&p.grid)),
        levels: hash(sikkatu_model::content_hash(&p.levels)),
        geology: hash(sikkatu_model::content_hash(&p.geology)),
        site: Some(hash(sikkatu_model::site_loads_hash(&p))),
    });
    assert_eq!(found(&p), []);
    p.geology.boreholes[0].x_mm = Mm(1600);
    let issues = found(&p);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].code, Code::StalePlan);
    let data = issues[0].data.as_ref().unwrap();
    assert_eq!(data["changed"], serde_json::json!(["geology"]));
    assert!(issues[0].message.contains("struct.derive"));
}

/// So do the loads: each block they were built from is named when it changes, and a project
/// without loads leaves the check out.
#[test]
fn stale_plan_loads() {
    let mut p = house_a();
    let suite = |p: &Project| {
        let r = verify(p, Some(Scope::Struct)).unwrap();
        let ran = r.checks_run.iter().any(|c| c == "stale-loads");
        // That nothing lies on the house at all is what the check `weights` says of it (PR 5.8).
        let (light, others): (Vec<_>, Vec<_>) = r
            .issues
            .into_iter()
            .partition(|i| i.code == Code::LoadsDiffer);
        assert!(light.is_empty() || ran && others.is_empty(), "{light:?}");
        (others, ran)
    };
    assert_eq!(suite(&p), (vec![], false), "no loads yet");
    let hash = |v: Result<sikkatu_model::Sha256Hex, serde_json::Error>| v.unwrap();
    p.loads.built_from = Some(sikkatu_model::LoadsBuiltFrom {
        structure: hash(sikkatu_model::content_hash(&p.structure)),
        arch: hash(sikkatu_model::content_hash(&p.arch)),
        lib: hash(sikkatu_model::lib_loads_hash(&p)),
        site: hash(sikkatu_model::site_loads_hash(&p)),
        norms: sikkatu_norms::package("sp-ru").unwrap().hash().clone(),
    });
    let case = serde_json::json!({
        "id": "lc-1", "name": "frame", "nature": "permanent", "gamma_f": 1.1,
        "long_share": 1.0, "source": "", "values": [], "loads": [], "total_kn": 0.0, "total_t": 0.0,
        "origin": {"op": 1, "rule": "loads.build"}
    });
    p.loads.cases = vec![serde_json::from_value(case).unwrap()];
    p.meta.next_id.insert("lc".into(), 2);
    assert_eq!(suite(&p), (vec![], true));
    type Change = fn(&mut Project);
    let changes: [(&str, Change); 5] = [
        ("struct", |p| {
            p.structure.beams[0].material = p.lib.materials[3].id.clone()
        }),
        ("arch", |p| {
            p.arch.spaces[4].kind = sikkatu_model::RoomKind::Office
        }),
        ("lib", |p| p.lib.materials[2].density_kg_m3.0 = 1800.0),
        ("site", |p| {
            p.site.ground_z_mm.as_mut().unwrap().value = Mm(-450)
        }),
        ("norms", |p| {
            p.loads.built_from.as_mut().unwrap().norms = sikkatu_model::sha256_hex(b"older")
        }),
    ];
    for (block, change) in changes {
        let mut q = p.clone();
        change(&mut q);
        let issues = suite(&q).0;
        assert_eq!(issues.len(), 1, "{block}: {issues:?}");
        assert_eq!(issues[0].code, Code::StalePlan, "{block}");
        assert_eq!(issues[0].severity, sikkatu_model::Severity::Warning);
        let data = issues[0].data.as_ref().unwrap();
        assert_eq!(data["block"], "loads");
        assert_eq!(data["changed"], serde_json::json!([block]));
        assert!(
            issues[0].message.contains("loads.build"),
            "{}",
            issues[0].message
        );
    }
    // The heat a wall and a window let through weighs nothing (PR 8.2).
    let said = sikkatu_model::Source::Assumption {
        reason: "test".into(),
    };
    let u = Some(sikkatu_model::Fact::new(sikkatu_model::Real(0.6), said));
    p.lib.wall_types[0].u_w_m2k = u.clone();
    p.lib.opening_types[0].u_w_m2k = u;
    assert_eq!(suite(&p), (vec![], true));
}

/// A beam between two nodes no column stands at, on two beams across it, the way the edge
/// of an opening lies.
#[test]
fn a_beam_on_two_beams() {
    let mut p = house_a();
    // A new axis at x = 7800 and a beam along it between the lines of y.
    let mut axis = p.grid[1].clone();
    axis.id = sikkatu_model::GrdId::new(8);
    axis.pos_mm = Mm(7800);
    p.grid.push(axis);
    let mut b = p.structure.beams[0].clone();
    b.id = BemId::new(35);
    let node = |y: u64| Node {
        x: sikkatu_model::GrdId::new(8),
        y: sikkatu_model::GrdId::new(y),
    };
    (b.a, b.b) = (node(5), node(6));
    p.structure.beams.push(b);
    p.meta.next_id.insert("bem".into(), 36);
    p.meta.next_id.insert("grd".into(), 9);
    assert_eq!(found(&p), []);
    let down = [
        ("beam", "bem-35"),
        ("on_beam", "bem-2"),
        ("on_column", "col-2"),
        ("on_cap", "ftg-2"),
        ("on_piles", "pil-3, pil-4"),
    ];
    assert_eq!(chain(&p, "bem-35").unwrap(), words(&down));
    // Without the beam under one of its ends it falls, and nothing else.
    without_beams(&mut p, &["bem-2"]);
    assert_eq!(named(&p, Code::LoadPathBroken), ["bem-35"]);
}
