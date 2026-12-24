// SPDX-License-Identifier: AGPL-3.0-or-later
//! The strength of sections (PR 5.1).
//!
//! - The samples of `tests/section` against another program, to the fifth digit, and against
//!   our own numbers to the last one: the same on every machine.
//! - Any section: it does not matter which way it is turned or mirrored, forces grown twice
//!   take twice as much, more steel does not make it weaker, and the materials of the norm
//!   package are the ones of its tables.

use std::collections::BTreeMap;
use std::path::PathBuf;

use proptest::prelude::*;
use serde::de::DeserializeOwned;
use serde_json::Value;
use sikkatu_design::sample::{Row, Sample};
use sikkatu_design::section::{materials, Concrete, Forces, Section, Steel};
use sikkatu_design::shape::{Bar, Shape};
use sikkatu_norms::{package, Duration};

fn read<T: DeserializeOwned>(name: &str) -> T {
    let dir = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/section"));
    let text = std::fs::read_to_string(dir.join(name)).unwrap();
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn the_strengths_are_those_of_another_program() {
    let all: BTreeMap<String, Vec<Value>> = read("reference.json");
    assert_eq!(all.len(), 12);
    for (name, refs) in all {
        let rows = read::<Sample>(&format!("{name}.json")).rows().unwrap();
        assert_eq!(rows.len(), refs.len(), "{name}");
        for (r, q) in rows.iter().zip(&refs) {
            let want = q["m_knm"].as_f64().unwrap();
            assert_eq!(q["n_kn"].as_f64(), Some(r.n_kn), "{name}");
            assert_eq!(q["side_deg"].as_f64(), Some(r.side_deg), "{name}");
            assert!(
                (r.m_knm - want).abs() <= 1e-5 * want + 2e-4,
                "{name}: {r:?}, not {want}"
            );
        }
    }
}

#[test]
fn the_same_numbers_on_every_machine() {
    let all: BTreeMap<String, Vec<Row>> = read("expected.json");
    for (name, want) in all {
        let rows = read::<Sample>(&format!("{name}.json")).rows().unwrap();
        assert_eq!(rows, want, "{name}");
    }
}

/// The diagram of a class: the tables of the package, weaker under what acts long and where
/// the concrete was cast upright.
#[test]
fn the_materials_of_the_package() {
    let norms = package("sp-ru").unwrap();
    let of = |d, up| materials(norms, "B25", "A500", d, up).unwrap();
    let (c, s) = of(Duration::Full, false);
    assert_eq!(
        (c.rb, c.eps_red, c.eps_even, c.eps_edge),
        (14.5, 0.0015, 0.002, 0.0035)
    );
    assert_eq!(
        (s.rs, s.rsc, s.es, s.eps_ult),
        (435.0, 400.0, 200_000.0, 0.025)
    );
    let (c, s) = of(Duration::Long, true);
    assert!((c.rb - 14.5 * 0.9 * 0.85).abs() < 1e-12);
    assert_eq!((s.rs, s.rsc), (435.0, 435.0));
    assert!(materials(norms, "B27", "A500", Duration::Full, false).is_none());
}

const A500: Steel = Steel {
    rs: 435.0,
    rsc: 400.0,
    es: 200_000.0,
    eps_ult: 0.025,
};

fn concrete(rb: f64) -> Concrete {
    Concrete {
        rb,
        eps_red: 0.0015,
        eps_even: 0.002,
        eps_edge: 0.0035,
    }
}

/// The sides of a rectangle and bars in it, 40 mm or more from its edges.
fn rectangle() -> impl Strategy<Value = (f64, f64, Vec<Bar>)> {
    let bars = prop::collection::vec((-1.0..1.0f64, -1.0..1.0f64, 100.0..800.0f64), 1..9);
    (200.0..600.0f64, 200.0..700.0f64, bars).prop_map(|(b, h, bars)| {
        let bars = bars.into_iter().map(|(x, y, area)| Bar {
            x: x * (b / 2.0 - 40.0),
            y: y * (h / 2.0 - 40.0),
            area,
        });
        (b, h, bars.collect())
    })
}

/// Forces from a pull to a thrust, kN and kNm.
fn forces() -> impl Strategy<Value = Forces> {
    (-300.0..2500.0f64, -200.0..200.0f64, -200.0..200.0f64)
        .prop_map(|(n, mx, my)| Forces::kn(n, mx, my))
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 1000,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn it_does_not_matter_which_way_a_section_lies(
        (b, h, bars) in rectangle(),
        rb in 8.5..30.0f64,
        f in forces(),
    ) {
        let used = |b: f64, h: f64, bars: Vec<Bar>, f: Forces| {
            Section::new(Shape::rect(b, h, bars).unwrap(), concrete(rb), A500).used(&f)
        };
        let moved = |to: fn(&Bar) -> (f64, f64)| -> Vec<Bar> {
            bars.iter().map(|q| { let (x, y) = to(q); Bar { x, y, area: q.area } }).collect()
        };
        let as_it_is = used(b, h, bars.clone(), f);
        let mirrored = used(b, h, moved(|q| (q.x, -q.y)), Forces { mx: -f.mx, ..f });
        let turned = used(h, b, moved(|q| (-q.y, q.x)), Forces { n: f.n, mx: f.my, my: -f.mx });
        prop_assert!((mirrored / as_it_is - 1.0).abs() < 1e-6, "{as_it_is} {mirrored}");
        prop_assert!((turned / as_it_is - 1.0).abs() < 1e-6, "{as_it_is} {turned}");
    }

    #[test]
    fn section_monotonic(
        (b, h, bars) in rectangle(),
        rb in 8.5..30.0f64,
        f in forces(),
        k in 0.1..0.9f64,
    ) {
        let shape = Shape::rect(b, h, bars).unwrap();
        let s = Section::new(shape.clone(), concrete(rb), A500);
        let used = s.used(&f);
        let part = s.used(&Forces { n: f.n * k, mx: f.mx * k, my: f.my * k });
        prop_assert!((part / used / k - 1.0).abs() < 1e-6, "{part} {used}");
        prop_assert_eq!(s.holds(&f), used <= 1.0);
        // The strains the code allows are the same, so a section may lose a little where its
        // steel is not where the forces want it; more than half a percent it does not.
        let more = Section::new(shape.with_steel(1.2), concrete(rb), A500).used(&f);
        prop_assert!(more <= used * 1.005, "{used} {more}");
    }

    /// The largest moment towards a side is where the section is used up.
    #[test]
    fn the_largest_moment_is_the_limit(
        (b, h, bars) in rectangle(),
        rb in 8.5..30.0f64,
        at in 0.02..0.98f64,
        side in 0.0..360.0f64,
    ) {
        let s = Section::new(Shape::rect(b, h, bars).unwrap(), concrete(rb), A500);
        let (pull, press) = s.along();
        let n = pull + (press - pull) * at;
        if let Some(m) = s.most(n, sikkatu_design::sample::towards(side)) {
            let used = s.used(&m.forces);
            prop_assert!((used - 1.0).abs() < 1e-6, "{used}");
        }
    }
}
