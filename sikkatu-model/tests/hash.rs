// SPDX-License-Identifier: AGPL-3.0-or-later
//! `content_hash_ignores_provenance`: a change of `origin`, `derived_from`, `built_from`
//! or `locked` alone keeps the content hash of a block, a change of any other field
//! changes it. `model_hash` is the hash of the whole record and sees every change. The hash of
//! the scheme the analysis reads sees only what the analysis reads (PR 4.4).

use std::path::PathBuf;

use serde_json::Value;
use sikkatu_model::*;

fn house_a() -> Project {
    let p =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/house-a/project.json");
    from_json_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn hash(v: &Value) -> Sha256Hex {
    content_hash(v).unwrap()
}

/// Every scalar leaf outside the provenance fields, as a JSON Pointer.
fn leaves(v: &Value, at: String, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if !canonical::PROVENANCE_FIELDS.contains(&k.as_str()) {
                    leaves(
                        x,
                        format!("{at}/{}", k.replace('~', "~0").replace('/', "~1")),
                        out,
                    );
                }
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                leaves(x, format!("{at}/{i}"), out);
            }
        }
        _ => out.push(at),
    }
}

fn perturb(v: &mut Value) {
    *v = match v.take() {
        Value::Number(n) => Value::from(n.as_f64().unwrap() + 1.0),
        Value::String(s) => Value::String(format!("{s}x")),
        Value::Bool(b) => Value::Bool(!b),
        Value::Null => Value::from(0),
        other => other,
    };
}

#[test]
fn content_hash_ignores_provenance() {
    let p = house_a();
    let arch = serde_json::to_value(&p.arch).unwrap();
    let h0 = hash(&arch);
    assert_eq!(
        content_hash(&p.arch).unwrap(),
        h0,
        "typed and JSON give one hash"
    );

    // Provenance alone: origin, derived_from, built_from, locked.
    let mut q = p.clone();
    q.arch.walls[0].origin = Some(Origin::new(7, "plan.walls"));
    q.arch.spaces[2].origin = None;
    q.arch.derived_from = Some(sha256_hex(b"brief"));
    assert_eq!(content_hash(&q.arch).unwrap(), h0);
    let mut locked = arch.clone();
    locked["walls"][0]["locked"] = Value::Bool(true);
    locked["openings"][1]["locked"] = Value::Bool(false);
    assert_eq!(hash(&locked), h0);
    let st0 = content_hash(&p.structure).unwrap();
    q.structure.derived_from = Some(StructDerivedFrom {
        arch: sha256_hex(b"a"),
        grid: sha256_hex(b"g"),
        levels: sha256_hex(b"l"),
        geology: sha256_hex(b"s"),
        site: Some(sha256_hex(b"t")),
    });
    q.structure.piles[0].origin = Some(Origin::new(3, "struct.derive"));
    assert_eq!(content_hash(&q.structure).unwrap(), st0);
    let loads0 = content_hash(&p.loads).unwrap();
    q.loads.built_from = Some(LoadsBuiltFrom {
        structure: sha256_hex(b"s"),
        arch: sha256_hex(b"a"),
        lib: sha256_hex(b"l"),
        site: sha256_hex(b"t"),
        norms: sha256_hex(b"n"),
    });
    assert_eq!(content_hash(&q.loads).unwrap(), loads0);
    // Order of elements is not content: the canonical order is by id.
    let mut shuffled = p.clone();
    shuffled.arch.walls.reverse();
    assert_eq!(content_hash(&shuffled.arch).unwrap(), h0);
    // The whole project leaves out meta.
    let mut m = p.clone();
    m.meta.updated_at = Timestamp::parse("2027-01-01T00:00:00Z").unwrap();
    m.meta.next_id.insert("wal".into(), 1000);
    assert_eq!(content_hash(&m).unwrap(), content_hash(&p).unwrap());
    assert_ne!(m.model_hash().unwrap(), p.model_hash().unwrap());
    // model_hash sees provenance.
    assert_ne!(q.model_hash().unwrap(), p.model_hash().unwrap());

    // Any other field changes the hash: every leaf of these blocks, one at a time.
    for (name, block) in [
        ("arch", arch),
        ("lib", serde_json::to_value(&p.lib).unwrap()),
        ("levels", serde_json::to_value(&p.levels).unwrap()),
        ("grid", serde_json::to_value(&p.grid).unwrap()),
        ("site", serde_json::to_value(&p.site).unwrap()),
        (
            "struct.footings",
            serde_json::to_value(&p.structure.footings).unwrap(),
        ),
    ] {
        let h = hash(&block);
        let mut ptrs = Vec::new();
        leaves(&block, String::new(), &mut ptrs);
        assert!(ptrs.len() >= 8, "{name}");
        for ptr in ptrs {
            let mut v = block.clone();
            perturb(v.pointer_mut(&ptr).unwrap());
            assert_ne!(hash(&v), h, "{name}{ptr} did not change the hash");
        }
    }
}

/// An analysis stays one of the house while only names, words and the marks of who made what
/// change, and goes stale with anything it reads: a section, a pile, a factor, the norms.
#[test]
fn the_scheme_of_a_house_has_a_hash_of_its_own() {
    use sikkatu_model::results::scheme_hash;
    let norms = sha256_hex(b"the norms");
    let p = house_a();
    let hash = |p: &Project| scheme_hash(p, &norms).unwrap();
    let first = hash(&p);

    let mut same = p.clone();
    same.grid[0].label = "Q".into();
    same.arch.spaces[0].name = "Another room".into();
    same.levels[0].name = "Another storey".into();
    same.arch.walls.clear();
    same.structure.columns[0].origin = None;
    same.structure.derived_from = None;
    same.lib.materials[0].grade = "other words".into();
    assert_eq!(hash(&same), first);

    let changed = |change: &dyn Fn(&mut Project)| {
        let mut p = p.clone();
        change(&mut p);
        hash(&p)
    };
    let others = [
        changed(&|p| p.lib.sections[0].b_mm = Mm(p.lib.sections[0].b_mm.0 + 50)),
        changed(&|p| p.lib.materials[0].norm_class = "B40".into()),
        changed(&|p| p.structure.piles[0].x_mm = Mm(p.structure.piles[0].x_mm.0 + 10)),
        changed(&|p| p.structure.piles[0].k_v_kn_per_mm.value = Real(9.0)),
        changed(&|p| p.structure.slabs[0].thickness_mm = Mm(200)),
        changed(&|p| p.grid[0].pos_mm = Mm(p.grid[0].pos_mm.0 + 100)),
        changed(&|p| p.levels[0].height_mm = Mm(p.levels[0].height_mm.0 + 100)),
        scheme_hash(&p, &sha256_hex(b"other norms")).unwrap(),
    ];
    let mut seen = std::collections::BTreeSet::from([first]);
    for (i, h) in others.into_iter().enumerate() {
        assert!(seen.insert(h), "change {i} does not show");
    }
}
