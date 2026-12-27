// SPDX-License-Identifier: AGPL-3.0-or-later
//! `struct.derive` on the two sample houses (PR 4.2): the frame and the piles of `house-a`
//! against `tests/fixtures/house-a/expected/struct.json`, which a separate calculation
//! gives; the raft of `house-b`; the ids that stay when the frame is made again.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde_json::Value;
use sikkatu_model::{
    from_json_str, BeamKind, FootingKind, FoundationKind, GridDir, Mm, Node, Project, SecId,
    SlabKind, SpanType,
};
use sikkatu_norms::country::Country;
use sikkatu_struct::{derive, place_of, Report};

fn fixtures(rel: &str) -> String {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
    std::fs::read_to_string(dir.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// A sample without its frame.
fn plan_of(name: &str) -> Project {
    let mut p = from_json_str(&fixtures(&format!("{name}/project.json"))).unwrap();
    p.structure = Default::default();
    p.lib.sections.clear();
    p
}

/// The materials and the piles of the files of `house-a`.
fn own_files(p: &Project) -> Country {
    let read = |what: &str| fixtures(&format!("house-a/inputs/local/th-{what}.json"));
    place_of(p)
        .country
        .with_local(Some(&read("materials")), Some(&read("piles")))
        .unwrap()
}

fn made(p: &Project, c: &Country) -> (Project, Report) {
    derive(p, c, 7).unwrap_or_else(|e| panic!("{e:?}"))
}

fn name(n: &Node) -> String {
    format!("{}/{}", n.x, n.y)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap().to_string()
}

/// Sizes are within one step of 50 mm.
fn near(p: &Project, id: &SecId, want: &Value, what: &str) {
    let s = p.lib.sections.iter().find(|s| s.id == *id).unwrap();
    for (got, want) in [(s.b_mm.0, &want[0]), (s.h_mm.0, &want[1])] {
        let off = got - want.as_i64().unwrap();
        assert!(off.abs() <= 50, "{what}: {got} for {want}");
    }
}

#[test]
fn derive_house_a() {
    let want: Value = serde_json::from_str(&fixtures("house-a/expected/struct.json")).unwrap();
    let plan = plan_of("house-a");
    let (p, report) = made(&plan, &own_files(&plan));
    let s = &p.structure;
    let list = |k: &str| want[k].as_array().unwrap();
    let choice = s.foundation_choice.as_ref().unwrap();
    assert_eq!((choice.kind, choice.rule), (FoundationKind::PileCaps, 5));

    // The columns: their nodes, levels, loads within 1 %, and the piles under each.
    let mut at: BTreeMap<String, usize> = BTreeMap::new();
    for (i, c) in s.columns.iter().enumerate() {
        at.insert(name(&c.node), i);
    }
    assert_eq!(at.len(), list("columns").len());
    for w in list("columns") {
        let node = text(&w["node"]);
        let i = at[&node];
        let c = &s.columns[i];
        assert_eq!(Value::from(c.bottom_z_mm.0), w["bottom_z_mm"], "{node}");
        assert_eq!(Value::from(c.top_z_mm.0), w["top_z_mm"], "{node}");
        near(&p, &c.section, &w["section_mm"], &node);
        let under = &report.under[i];
        assert_eq!(under.column, c.id);
        let kn = w["load_kn"].as_f64().unwrap();
        assert!((under.load_kn - kn).abs() <= 0.01 * kn, "{node}: {under:?}");
        let piles: Vec<_> = s
            .piles
            .iter()
            .filter(|x| x.column.as_ref() == Some(&c.id))
            .collect();
        assert_eq!(Value::from(piles.len()), w["piles"], "{node}");
        for x in piles {
            assert_eq!(x.borehole.as_str(), w["borehole"], "{node}");
            let zone = &want["pile"]["zones"][x.borehole.as_str()];
            assert_eq!(Value::from(x.length_mm.0), zone["length_mm"], "{node}");
            assert_eq!(Value::from(x.head_z_mm.0), want["pile"]["head_z_mm"]);
        }
    }
    assert_eq!(report.pile.as_deref(), want["pile"]["id"].as_str());
    for z in &report.zones {
        let w = &want["pile"]["zones"][z.borehole.as_str()];
        let kn = w["allow_kn"].as_f64().unwrap();
        assert!((z.allow_kn - kn).abs() <= 0.01 * kn, "{z:?}");
        assert_eq!(serde_json::to_value(z.by).unwrap(), w["by"], "{z:?}");
    }

    // The beams of both decks and the grade beams, by their kind and nodes.
    let key = |kind: &str, a: &str, b: &str| {
        let mut ends = [a.to_string(), b.to_string()];
        ends.sort();
        format!("{kind} {} {}", ends[0], ends[1])
    };
    let mut beams: BTreeMap<String, (&SecId, i64)> = BTreeMap::new();
    for b in &s.beams {
        let kind = match b.kind {
            BeamKind::Floor => "floor",
            BeamKind::Roof => "roof",
            BeamKind::Lintel => "lintel",
        };
        let kind = format!("{kind} {}", b.level);
        assert_eq!(b.top_z_mm, None, "the shed roof is low");
        beams.insert(key(&kind, &name(&b.a), &name(&b.b)), (&b.section, 0));
    }
    for f in s
        .footings
        .iter()
        .filter(|f| f.kind == FootingKind::GradeBeam)
    {
        let (a, b) = (f.a.as_ref().unwrap(), f.b.as_ref().unwrap());
        let section = f.section.as_ref().unwrap();
        beams.insert(key("grade", &name(a), &name(b)), (section, f.top_z_mm.0));
    }
    assert_eq!(beams.len(), list("beams").len() + list("grade_beams").len());
    for w in list("beams").iter().chain(list("grade_beams")) {
        let kind = match w["kind"].as_str() {
            Some(k) => format!("{k} {}", text(&w["level"])),
            None => "grade".to_string(),
        };
        let k = key(&kind, &text(&w["a"]), &text(&w["b"]));
        let (section, top) = beams.get(&k).unwrap_or_else(|| panic!("no {k}"));
        near(&p, section, &w["section_mm"], &k);
        assert_eq!(*top, w["top_z_mm"].as_i64().unwrap_or(0), "{k}");
    }

    // The slabs by the rectangle they cover.
    assert_eq!(s.slabs.len(), list("slabs").len());
    for w in list("slabs") {
        let corner = |k: &str| (w[k][0].as_i64().unwrap(), w[k][1].as_i64().unwrap());
        let found = s.slabs.iter().find(|x| {
            let xs = || x.contour.iter().map(|q| q.0 .0);
            let ys = || x.contour.iter().map(|q| q.1 .0);
            let low = (xs().min().unwrap(), ys().min().unwrap());
            let high = (xs().max().unwrap(), ys().max().unwrap());
            low == corner("from") && high == corner("to")
        });
        let x = found.unwrap_or_else(|| panic!("no slab {w}"));
        assert_eq!((x.kind, x.span_type), (SlabKind::Floor, SpanType::TwoWay));
        assert_eq!(x.level.as_str(), w["level"]);
        assert_eq!(Value::from(x.thickness_mm.0), w["thickness_mm"]);
        let holes: Vec<&str> = x.holes.iter().map(|h| h.as_str()).collect();
        assert_eq!(serde_json::json!(holes), w["holes"]);
    }

    // One cap under each column.
    let caps: Vec<_> = s
        .footings
        .iter()
        .filter(|f| f.kind == FootingKind::PileCap)
        .collect();
    assert_eq!(caps.len(), s.columns.len());
    for f in caps {
        assert_eq!(Value::from(f.top_z_mm.0), want["caps"]["top_z_mm"]);
        let thick = f.thickness_mm.unwrap().0;
        assert_eq!(Value::from(thick), want["caps"]["thickness_mm"]);
    }
}

/// `house-b` stands on loose sand under its floor: a raft, one contour round both parts of
/// the house, piles under every column and between them along the outside walls; `house-a`
/// on caps.
#[test]
fn derive_house_b() {
    let plan = plan_of("house-b");
    let (p, report) = made(&plan, place_of(&plan).country);
    let s = &p.structure;
    let choice = s.foundation_choice.as_ref().unwrap();
    assert_eq!((choice.kind, choice.rule), (FoundationKind::Raft, 2));
    assert!(choice.reason.contains("bh-1"), "{}", choice.reason);
    assert_eq!(s.footings.len(), 1);
    let raft = &s.footings[0];
    assert_eq!((raft.kind, raft.top_z_mm), (FootingKind::Raft, Mm(-100)));
    let ring = raft.contour.as_ref().unwrap();
    let ring = sikkatu_geom::Poly::new(
        ring.iter()
            .map(|q| sikkatu_geom::Pt::new(q.0 .0, q.1 .0))
            .collect(),
    );
    assert_eq!(ring.points().len(), 6, "an L goes round an L");
    assert_eq!(raft.piles.len(), s.piles.len());
    for x in &s.piles {
        assert!(
            ring.contains(sikkatu_geom::Pt::new(x.x_mm.0, x.y_mm.0)),
            "{}",
            x.id
        );
    }
    for (c, u) in s.columns.iter().zip(&report.under) {
        assert_eq!(c.bottom_z_mm, Mm(-100));
        assert!((1..=4).contains(&u.piles), "{u:?}");
    }
    assert!(s.piles.iter().any(|x| x.column.is_none()), "{report:?}");
    // The gable roof: columns that go up to it, and beams on them.
    let above: Vec<_> = s.beams.iter().filter(|b| b.top_z_mm.is_some()).collect();
    assert!(!above.is_empty());
    let top = |n: &Node| s.columns.iter().find(|c| c.node == *n).unwrap().top_z_mm;
    for b in above {
        assert_eq!(b.top_z_mm, Some(top(&b.a)), "{}", b.id);
        assert_eq!(top(&b.a), top(&b.b), "{}", b.id);
    }
    // The user asks for caps against the ground: caps, and a warning in words.
    let mut plan = plan;
    plan.design_settings.foundation = Some(FoundationKind::PileCaps);
    let (p, _) = made(&plan, place_of(&plan).country);
    let choice = p.structure.foundation_choice.unwrap();
    assert_eq!((choice.kind, choice.rule), (FoundationKind::PileCaps, 1));
    assert!(choice.reason.contains("bh-1"), "{}", choice.reason);
}

fn ids(p: &Project) -> BTreeSet<String> {
    let s = &p.structure;
    let mut out: BTreeSet<String> = s.columns.iter().map(|x| x.id.to_string()).collect();
    out.extend(s.beams.iter().map(|x| x.id.to_string()));
    out.extend(s.slabs.iter().map(|x| x.id.to_string()));
    out.extend(s.footings.iter().map(|x| x.id.to_string()));
    out.extend(s.piles.iter().map(|x| x.id.to_string()));
    out
}

/// The same plan gives the same frame, whole, with who made it and when. After the plan
/// changes an element of the same kind at the same nodes keeps its number, a new one
/// takes the next and the number of one that is gone is not given again.
#[test]
fn derive_keeps_ids() {
    let plan = plan_of("house-a");
    let country = own_files(&plan);
    let (first, report) = made(&plan, &country);
    assert_eq!((report.kept, report.gone), (0, 0));
    assert_eq!(report.made, ids(&first).len());
    let (again, report) = derive(&first, &country, 9).unwrap();
    assert_eq!((report.made, report.gone), (0, 0));
    assert_eq!(again.structure, first.structure);
    assert_eq!(again.lib, first.lib);

    // The axis 2 goes 300 mm to the east with its walls: every node is the same axis pair.
    let mut moved = first.clone();
    let axis = moved
        .grid
        .iter_mut()
        .find(|g| g.dir == GridDir::X && g.pos_mm == Mm(6000))
        .unwrap();
    axis.pos_mm = Mm(6300);
    let shift = |q: &mut sikkatu_model::Xy| {
        if q.0 == Mm(6000) {
            q.0 = Mm(6300);
        }
    };
    for w in &mut moved.arch.walls {
        shift(&mut w.a);
        shift(&mut w.b);
    }
    for s in &mut moved.arch.spaces {
        s.contour.iter_mut().for_each(shift);
    }
    let (next, report) = derive(&moved, &country, 11).unwrap();
    let by_node = |p: &Project| -> BTreeMap<String, String> {
        let s = &p.structure;
        let columns = s.columns.iter().map(|c| (name(&c.node), c.id.to_string()));
        let beams = s.beams.iter().map(|b| {
            let key = format!("{:?} {} {}", b.kind, name(&b.a), name(&b.b));
            (key, b.id.to_string())
        });
        columns.chain(beams).collect()
    };
    assert_eq!(by_node(&next), by_node(&first));
    let slabs = |p: &Project| -> Vec<String> {
        p.structure.slabs.iter().map(|s| s.id.to_string()).collect()
    };
    assert_eq!(slabs(&next), slabs(&first));
    // Where a column needs a pile more or less, that one is new or gone.
    let (old, new) = (ids(&first), ids(&next));
    assert_eq!(report.made, new.difference(&old).count());
    assert_eq!(report.gone, old.difference(&new).count());
    for id in new.difference(&old).chain(old.difference(&new)) {
        assert_eq!(sikkatu_model::split_id(id).unwrap().0, "pil", "{id}");
    }
    // A number that was given is not given again: a column someone took out of the model
    // comes back under a new one.
    let mut less = first.clone();
    less.structure.columns.pop();
    let (back, _) = derive(&less, &country, 13).unwrap();
    let last = &back.structure.columns.last().unwrap().id;
    assert_eq!(last.as_str(), format!("col-{}", first.meta.next_id["col"]));
    // Who made an element and when stays on what did not change.
    let origin = |p: &Project, i: usize| p.structure.columns[i].origin.clone().unwrap().op.get();
    assert_eq!((origin(&next, 0), origin(&next, 1)), (7, 7));
    let slab = |p: &Project| p.structure.slabs[0].origin.clone().unwrap().op.get();
    assert_eq!((slab(&first), slab(&next)), (7, 11));
}

/// An opening for a pipe goes with the raft it was made in when the house gets pile caps, and
/// one in a slab that stays keeps its place (PR 8.2).
#[test]
fn derive_takes_openings_with_their_slab() {
    let mut p = plan_of("house-a");
    let country = own_files(&p);
    p.design_settings.foundation = Some(FoundationKind::Raft);
    let (mut p, _) = made(&p, &country);
    let raft = p.structure.footings.iter();
    let raft = raft.clone().find(|f| f.kind == FootingKind::Raft).unwrap();
    let hosts = [raft.id.to_string(), p.structure.slabs[0].id.to_string()];
    for (i, host) in hosts.iter().enumerate() {
        let o = serde_json::json!({
            "id": format!("mop-{}", i + 1), "host": host, "kind": "sewer", "shape": {"d_mm": 150},
            "x_mm": 3000, "y_mm": 3000, "for": [],
        });
        p.mep.openings.push(serde_json::from_value(o).unwrap());
    }
    let (same, report) = derive(&p, &country, 9).unwrap();
    assert_eq!((same.mep.openings.len(), report.openings.len()), (2, 0));
    p.design_settings.foundation = Some(FoundationKind::PileCaps);
    let (q, report) = derive(&p, &country, 9).unwrap();
    let left: Vec<&str> = q.mep.openings.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(left, ["mop-2"]);
    let gone: Vec<&str> = report.openings.iter().map(|id| id.as_str()).collect();
    assert_eq!(gone, ["mop-1"]);
    let broken = sikkatu_model::validate(&q);
    let missing = broken
        .iter()
        .filter(|i| i.code == sikkatu_model::Code::RefMissing);
    assert_eq!(missing.count(), 0, "{broken:?}");
}
