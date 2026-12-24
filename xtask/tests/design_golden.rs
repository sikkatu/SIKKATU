// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask design-golden` (PR 5.2), and whether its bars are enough for those who reckon
//! them another way.

use sikkatu_model::design::Design;
use sikkatu_model::{Code, Project};
use sikkatu_verify::{verify_in, Beside, Scope};
use xtask::design::{designed, differing, run, SAMPLES};

#[test]
fn the_bars_of_the_samples_match() {
    let root = xtask::workspace_root();
    assert_eq!(differing(&root), Ok(Vec::new()));
    assert_eq!(run(&["--force".to_string()]), 2);
    assert_eq!(run(&[]), 0);
}

/// The check `design` shares no code with the choice: it finds nothing in the bars that were
/// chosen, and finds every one of the ways to spoil them.
#[test]
fn the_bars_of_the_samples_are_enough() {
    for name in SAMPLES {
        let (p, forces, d) = designed(&xtask::workspace_root(), name).unwrap();
        let codes = |d: &Design, p: &Project| -> Vec<(Code, String)> {
            let beside = Beside {
                design: Some(d),
                forces: Some(&forces),
                ..Beside::default()
            };
            let found = verify_in(p, Some(Scope::Design), beside).unwrap().issues;
            let what = |i: &sikkatu_model::Issue| {
                let data = i.data.as_ref().unwrap();
                let word = data.get("check").or(data.get("rule"));
                word.and_then(|w| w.as_str()).unwrap_or("").to_string()
            };
            found.iter().map(|i| (i.code, what(i))).collect()
        };
        assert_eq!(codes(&d, &p), [], "{name}");
        assert!(d.summary.watch.is_empty(), "{name}: {:?}", d.summary.watch);

        // Stirrups three times as far apart, thinner bars at the bottom of every beam, the
        // bars of both directions at one height, a beam forgotten: each is found.
        let [mut wide, mut thin, mut flat, mut bare] = [(); 4].map(|()| d.clone());
        for l in wide.lines.iter_mut().flat_map(|l| &mut l.spans) {
            l.ties.near_mm *= 3;
            l.ties.between_mm *= 3;
        }
        for l in &mut thin.lines {
            l.bottom_d_mm = 6;
        }
        for l in &mut flat.lines {
            (l.over_mm, l.under_mm) = (25, 25);
        }
        bare.lines.pop();
        let has = |d: &Design, code: Code, word: &str| {
            let found = codes(d, &p);
            assert!(
                found.iter().any(|(c, w)| *c == code && w == word),
                "{name}, {word}: {found:?}"
            );
        };
        has(&wide, Code::DetailingViolation, "step");
        has(&thin, Code::UtilOver, "strength");
        has(&thin, Code::DetailingViolation, "thin");
        has(&flat, Code::DetailingViolation, "joint");
        has(&bare, Code::DetailingViolation, "least");
    }
}

/// What makes the bars easy to tie and hard to spoil, in the files of both samples: few
/// diameters no eye takes for one another, bars only of these, a second row and the other
/// direction where they pass each other, shear stronger than bending, strength left after every
/// mistake.
#[test]
fn the_rules_of_the_bars_hold() {
    let own = sikkatu_design::practice::practice();
    for name in SAMPLES {
        let file = xtask::workspace_root().join(format!("tests/design/{name}.design.json"));
        let d: Design = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let set = &d.steel.diameters_mm;
        assert!(!set.is_empty() && set.len() <= own.main.kinds, "{set:?}");
        assert!(set[0] >= own.main.least_mm, "{set:?}");
        let apart = |w: &[i64]| w[1] - w[0] >= own.main.apart_mm;
        assert!(set.windows(2).all(apart), "{set:?}");

        let mut used = std::collections::BTreeSet::new();
        for c in &d.columns {
            assert!(c.used.0 <= 1.0 && c.shear.0 <= 1.0, "{name}: {}", c.id);
            assert_eq!(c.bars.n % 4, 0, "the same bars at every side");
            used.insert(c.bars.d_mm);
        }
        for l in &d.lines {
            let more = l.supports.iter().filter_map(|s| s.more);
            let more: Vec<_> = more.chain(l.spans.iter().filter_map(|s| s.more)).collect();
            used.extend([l.top_d_mm, l.bottom_d_mm]);
            used.extend(more.iter().map(|m| m.d_mm));
            assert_eq!(l.supports.len(), l.spans.len() + 1);
            for s in &l.spans {
                let faces = s.top.iter().chain([&s.bottom]).flatten();
                let fits =
                    |f: &sikkatu_model::design::FaceUsed| f.used.0 <= 1.0 && f.crack.0 <= 1.0;
                assert!(faces.clone().all(fits), "{name}: {}", s.id);
                // Up to so many times the load the beam bends before it is sheared.
                let bends = s
                    .bends_at
                    .map_or(own.beam.warns, |b| b.0.min(own.beam.warns));
                assert!(s.ties.used.0 * bends <= 1.01, "{name}: {}", s.id);
            }
        }
        assert_eq!(used.into_iter().collect::<Vec<_>>(), *set, "{name}");
        // Along X over the beams along Y at the top, and over them at the bottom.
        let of = |x: bool| d.lines.iter().filter(move |l| l.along_x == x);
        for x in of(true) {
            assert!(x.over_mm < x.under_mm && x.row_mm >= 2 * (x.under_mm - x.over_mm));
        }
        assert!(of(false).all(|y| y.over_mm > y.under_mm), "{name}");

        let left = d.columns.iter().flat_map(|c| c.left.values());
        let spans = d.lines.iter().flat_map(|l| &l.spans);
        let left = left.chain(spans.flat_map(|s| s.left.values()));
        assert!(
            left.clone().count() > 100 && left.clone().all(|v| v.0 >= 1.0),
            "{name}"
        );
        let least = left.map(|v| v.0).fold(f64::INFINITY, f64::min);
        assert_eq!(d.summary.forgives.unwrap().carries.0, least, "{name}");
    }
}
