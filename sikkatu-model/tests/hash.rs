// SPDX-License-Identifier: AGPL-3.0-or-later
//! `content_hash_ignores_provenance`: a change of `origin`, `derived_from`, `built_from`
//! or `locked` alone keeps the content hash of a block, a change of any other field
//! changes it. `model_hash` is the hash of the whole record and sees every change.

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
