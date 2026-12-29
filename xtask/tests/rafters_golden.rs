// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask rafters-golden` (PR 5.7), and whether its members are enough for one who reckons
//! them another way.

use sikkatu_model::rafters::{Made, PartKind, RoofFrame};
use sikkatu_model::{Code, Project};
use sikkatu_verify::{verify_in, Beside, Scope};
use xtask::rafters::{differing, framed, run, MATERIALS};

#[test]
fn the_rafters_of_the_sample_match() {
    let root = xtask::workspace_root();
    // Two of the sample, then two houses with terraces, one of them with its frame.
    assert_eq!(differing(&root), Ok((Vec::new(), 5)));
    assert_eq!(run(&["--force".to_string()]), 2);
    assert_eq!(run(&[]), 0);
}

fn codes(p: &Project, f: &RoofFrame) -> Vec<Code> {
    let beside = Beside {
        rafters: Some(f),
        ..Beside::default()
    };
    let found = verify_in(p, Some(Scope::Design), beside).unwrap().issues;
    found.iter().map(|i| i.code).collect()
}

/// The check `rafters` shares no code with the choice: it finds nothing in the frame that was
/// chosen, and finds every one of the ways to spoil it.
#[test]
fn the_rafters_of_the_sample_are_enough() {
    for material in MATERIALS {
        let (p, f) = framed(&xtask::workspace_root(), material).unwrap();
        assert_eq!(codes(&p, &f), [], "{material}");

        // Rafters half as high or of a thin tube, every other foot forgotten, the men who mend
        // the roof forgotten, another roof.
        let mut thin = f.clone();
        for x in thin.parts.iter_mut().filter(|x| x.kind == PartKind::Rafter) {
            x.made = match material {
                "steel" => Made {
                    name: Some("SHS38x38x2".into()),
                    ..x.made.clone()
                },
                _ => Made {
                    h_mm: x.made.h_mm / 2.0,
                    ..x.made.clone()
                },
            };
        }
        assert!(codes(&p, &thin).contains(&Code::UtilOver), "{material}");
        let mut fewer = f.clone();
        let mut n = 0;
        fewer.feet.retain(|_| {
            n += 1;
            n % 2 == 0
        });
        assert!(
            codes(&p, &fewer).contains(&Code::EquilibriumError),
            "{material}"
        );
        let mut empty = f.clone();
        for x in &mut empty.feet {
            x.most_kn = x.weight_kn;
        }
        assert_eq!(codes(&p, &empty), [Code::EquilibriumError], "{material}");
        let mut other = p.clone();
        other.arch.roofs[0].overhang_mm.0 += 100;
        assert_eq!(codes(&other, &f), [Code::StaleRoof], "{material}");
    }
}
