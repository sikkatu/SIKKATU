// SPDX-License-Identifier: AGPL-3.0-or-later
//! `delta_roundtrip`: for pairs of models from the samples and from random edits of
//! `house-a`, the delta applied backward to the new model gives the old one byte for
//! byte, applied forward to the old one gives the new one, and equal models give an
//! empty delta. The delta leaves `meta` out, so the comparison puts `meta` back first.

use std::path::PathBuf;

use proptest::prelude::*;
use sikkatu_model::*;

fn load(name: &str) -> Project {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../tests/fixtures/{name}/project.json"));
    from_json_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn text(p: &Project) -> String {
    p.to_canonical_json().unwrap()
}

/// The roundtrip properties for one pair; returns the delta length.
fn roundtrip(old: &Project, new: &Project) -> usize {
    let d = delta(old, new).unwrap();
    let mut back = revert_delta(new, &d).unwrap();
    back.meta = old.meta.clone();
    assert_eq!(text(&back), text(old), "backward");
    let mut fwd = apply_delta(old, &d).unwrap();
    fwd.meta = new.meta.clone();
    assert_eq!(text(&fwd), text(new), "forward");
    // The delta survives the journal: JSON out and in.
    let line = serde_json::to_string(&d).unwrap();
    let again: Vec<DeltaEntry> = serde_json::from_str(&line).unwrap();
    assert_eq!(again, d);
    assert!(
        d.iter().all(|e| !e.path.starts_with("/meta")),
        "meta is not in a delta"
    );
    d.len()
}

#[test]
fn delta_roundtrip_on_samples() {
    let names = ["empty", "house-a", "house-b"];
    for a in names {
        for b in names {
            let (pa, pb) = (load(a), load(b));
            let n = roundtrip(&pa, &pb);
            assert_eq!(n == 0, a == b, "{a} -> {b}: {n} entries");
        }
    }
}

#[test]
fn delta_entries_name_elements_and_blocks() {
    let old = load("house-a");
    let mut new = old.clone();
    new.arch.walls[3].height_mm = Mm(3000);
    new.structure.piles.remove(0);
    let mut w = new.arch.walls[0].clone();
    w.id = WalId::new(99);
    new.arch.walls.push(w);
    new.site.ground_z_mm = None;
    new.meta.updated_at = Timestamp::parse("2026-02-01T00:00:00Z").unwrap();
    let d = delta(&old, &new).unwrap();
    let got: Vec<(&str, &str, bool, bool)> = d
        .iter()
        .map(|e| {
            (
                e.id.as_str(),
                e.path.as_str(),
                e.before.is_null(),
                e.after.is_null(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("wal-4", "/height_mm", false, false),
            ("wal-99", "", true, false),
            ("", "/site/ground_z_mm", false, true),
            ("pil-1", "", false, true),
        ]
    );
    roundtrip(&old, &new);
}

/// A random edit of house-a that keeps the model loadable.
#[derive(Clone, Debug)]
enum Edit {
    WallHeight(usize, i64),
    DropOpening(usize),
    CopyWall(usize),
    DropOrigin(usize),
    NorthAngle(i32),
    DerivedFrom(u8),
    LevelsCount(u8),
    PileColumn(usize),
}

fn edit() -> impl Strategy<Value = Edit> {
    prop_oneof![
        (0usize..100, 100i64..3100).prop_map(|(i, h)| Edit::WallHeight(i, h)),
        (0usize..100).prop_map(Edit::DropOpening),
        (0usize..100).prop_map(Edit::CopyWall),
        (0usize..100).prop_map(Edit::DropOrigin),
        (-359i32..360).prop_map(Edit::NorthAngle),
        any::<u8>().prop_map(Edit::DerivedFrom),
        (1u8..4).prop_map(Edit::LevelsCount),
        (0usize..100).prop_map(Edit::PileColumn),
    ]
}

fn apply(p: &mut Project, e: &Edit) {
    let pick = |n: usize, i: usize| if n == 0 { None } else { Some(i % n) };
    match *e {
        Edit::WallHeight(i, h) => {
            if let Some(i) = pick(p.arch.walls.len(), i) {
                p.arch.walls[i].height_mm = Mm(h);
            }
        }
        Edit::DropOpening(i) => {
            if let Some(i) = pick(p.arch.openings.len(), i) {
                p.arch.openings.remove(i);
            }
        }
        Edit::CopyWall(i) => {
            if let Some(i) = pick(p.arch.walls.len(), i) {
                let n = p.meta.next_id.get("wal").copied().unwrap_or(1);
                let mut w = p.arch.walls[i].clone();
                w.id = WalId::new(n);
                p.arch.walls.push(w);
                p.meta.next_id.insert("wal".into(), n + 1);
            }
        }
        Edit::DropOrigin(i) => {
            if let Some(i) = pick(p.structure.columns.len(), i) {
                p.structure.columns[i].origin = None;
            }
        }
        Edit::NorthAngle(a) => {
            let src = Source::Assumption {
                reason: "test".into(),
            };
            p.site.north_angle_deg = Some(Fact::new(Deg(f64::from(a) / 2.0), src));
        }
        Edit::DerivedFrom(b) => {
            p.arch.derived_from = Some(sha256_hex(&[b]));
        }
        Edit::LevelsCount(n) => {
            let src = Source::User {
                op: std::num::NonZeroU64::new(3).unwrap(),
                quote: "x".into(),
            };
            p.brief.levels_count = Some(Fact::new(n, src));
        }
        Edit::PileColumn(i) => {
            if let Some(i) = pick(p.structure.piles.len(), i) {
                p.structure.piles[i].column = None;
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn delta_roundtrip(edits in proptest::collection::vec(edit(), 0..8), swap in any::<bool>()) {
        let base = load("house-a");
        let mut changed = base.clone();
        for e in &edits {
            apply(&mut changed, e);
        }
        let (old, new) = if swap { (&changed, &base) } else { (&base, &changed) };
        let n = roundtrip(old, new);
        let same = text(&{ let mut c = changed.clone(); c.meta = base.meta.clone(); c }) == text(&base);
        prop_assert_eq!(n == 0, same);
    }
}
