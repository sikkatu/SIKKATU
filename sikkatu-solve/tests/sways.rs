// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the two sample houses sway by themselves (PR 6.1): against a separate calculation
//! (`tests/solve/<sample>.expected.json`, `sways`; `tests/solve/SOURCE.md` says how it was made),
//! and what of their loads sways with which floor.

use std::fs;
use std::path::Path;

use serde_json::Value;
use sikkatu_model::walls::{lay, made, Facing, FacingSaid, WallsSaid};
use sikkatu_model::{from_json_str, ColId, Load, LoadWhat, Mm, Origin, Project, SecId, Source};
use sikkatu_norms::package;
use sikkatu_solve::analyse;
use sikkatu_solve::house::House;
use sikkatu_solve::mass::mass;

fn tests_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

/// A sample changed before it gets its loads.
fn sample(name: &str, change: impl Fn(&mut Project)) -> Project {
    let path = tests_dir().join(format!("fixtures/{name}/project.json"));
    let mut p = from_json_str(&fs::read_to_string(path).unwrap()).unwrap();
    change(&mut p);
    p.loads = sikkatu_struct::build_loads(&p, 1).unwrap().0;
    p
}

#[test]
fn the_samples_sway_as_a_separate_calculation_says() {
    let norms = package("sp-ru").unwrap();
    for (name, count) in [("house-a", 24), ("house-b", 12)] {
        let text = tests_dir().join(format!("solve/{name}.expected.json"));
        let want: Value = serde_json::from_str(&fs::read_to_string(text).unwrap()).unwrap();
        let want = &want["sways"];
        let n = |v: &Value| v.as_f64().unwrap();
        let m = analyse(&sample(name, |_| ()), norms).unwrap().modal;
        let near = |got: f64, want: &Value, far: f64, what: &str| {
            let want = n(want);
            assert!(
                (got - want).abs() <= far,
                "{name}, {what}: {got}, separately {want}"
            );
        };
        near(m.total_mass_t.0, &want["total_mass_t"], 0.0015, "mass");
        for (got, want) in m
            .centre_mm
            .iter()
            .zip(want["centre_mm"].as_array().unwrap())
        {
            near(got.0, want, 1.0, "middle");
        }
        let levels = want["levels"].as_array().unwrap();
        assert_eq!(m.levels.len(), levels.len(), "{name}");
        for (got, want) in m.levels.iter().zip(levels) {
            near(got.z_mm.0, &want["z_mm"], 0.5, "level");
            near(got.mass_t.0, &want["mass_t"], 0.0015, "mass of a level");
        }
        // As many as move all but a twentieth of the house.
        assert_eq!(m.modes.len(), count, "{name}");
        assert!(m.enough() && m.moved_pct.x.0 >= 95.0 && m.moved_pct.y.0 >= 95.0);
        for (got, want) in m.modes.iter().zip(want["modes"].as_array().unwrap()) {
            let i = got.n;
            near(got.f_hz.0, &want["f_hz"], 0.0002, &format!("mode {i}, Hz"));
            let pct = want["eff_mass_pct"].as_array().unwrap();
            for (got, want) in got.eff_mass_pct.iter().zip(pct) {
                near(got.0, want, 0.06, &format!("mode {i}, mass"));
            }
            near(
                got.twist_pct.0,
                &want["twist_pct"],
                0.02,
                &format!("mode {i}, twist"),
            );
        }
    }
}

/// The mass is what the loads weigh, nine tenths of what is there always and a half of the
/// rest, with their factors: nothing is lost on the way to the joints.
#[test]
fn the_mass_is_that_of_the_loads() {
    let norms = package("sp-ru").unwrap();
    for name in ["house-a", "house-b"] {
        let p = sample(name, |_| ());
        let m = analyse(&p, norms).unwrap().modal;
        let of = |i: usize| p.loads.cases[i].loads.iter().map(Load::kn).sum::<f64>();
        let kn = 0.9 * (1.1 * of(0) + 1.3 * (of(1) + of(2))) + 0.5 * 1.3 * (of(3) + of(4));
        assert!(
            (m.total_mass_t.0 - kn / 9.81).abs() < 0.0006,
            "{name}: {kn}"
        );
        let all: f64 = m.levels.iter().map(|l| l.mass_t.0).sum();
        assert!((all - m.total_mass_t.0).abs() < 0.003, "{name}: {all}");
        assert_eq!(m.cases.len(), 5);
    }
}

/// What the loads of `p` that `take` picks weigh at each height of its scheme, t.
fn at_levels(p: &Project, take: impl Fn(&Load) -> bool) -> Vec<(f64, f64)> {
    let norms = package("sp-ru").unwrap();
    let mut p = p.clone();
    for c in &mut p.loads.cases {
        c.loads.retain(&take);
    }
    let house = House::new(&p, norms, &norms.analysis().forces, 1).unwrap();
    let m = mass(&house, &p, norms.vibration());
    let mut heights: Vec<f64> = house.scheme.joints.iter().map(|j| j[2]).collect();
    heights.sort_by(f64::total_cmp);
    heights.dedup();
    let of = |z: f64| {
        let joints = house.scheme.joints.iter().zip(&m.at);
        let here = joints.filter(|(j, _)| j[2] == z);
        here.map(|(_, m)| m).sum::<f64>()
    };
    heights.into_iter().map(|z| (z, of(z))).collect()
}

/// Of the walls of a storey half is held by the floor they stand on and half by the one over
/// them; the loads have all of them on the lower one. The share of a wall is 0.9 x 1.3.
#[test]
fn half_of_a_wall_sways_with_the_floor_over_it() {
    let p = sample("house-a", |_| ());
    let walls = |storey: usize| -> f64 {
        let level = &p.levels[storey].id;
        let mine = |l: &&Load| {
            let wall = p
                .arch
                .walls
                .iter()
                .find(|w| Some(w.id.as_str()) == l.from());
            l.what() == LoadWhat::Wall && wall.is_some_and(|w| &w.level == level)
        };
        let all = p.loads.cases.iter().flat_map(|c| &c.loads);
        all.filter(mine).map(Load::kn).sum::<f64>() * 0.9 * 1.3 / 9.81
    };
    let (lower, upper) = (walls(0), walls(1));
    assert!(lower > 10.0 && upper > 10.0, "{lower} {upper}");
    let got = at_levels(&p, |l| l.what() == LoadWhat::Wall);
    let at = |z: f64| got.iter().find(|l| l.0 == z).unwrap().1;
    for (z, want) in [(3100.0, (lower + upper) / 2.0), (6200.0, upper / 2.0)] {
        assert!((at(z) - want).abs() < 1e-6, "{z}: {} for {want}", at(z));
    }
    let below: f64 = got.iter().filter(|l| l.0 < 0.0).map(|l| l.1).sum();
    assert!((below - lower / 2.0).abs() < 1e-6, "{below} for {lower}");
}

/// Facing bricks of two storeys stand on the foundation, and the loads have all of them there.
/// They are tied to the walls behind them: of those of the upper storey half sways with its
/// floor and half with the roof, and none with the foundation.
#[test]
fn a_facing_sways_with_its_own_storey() {
    let faced = sample("house-a", |p| {
        p.design_settings.wall_layers = Some(WallsSaid {
            outer: None,
            inner: None,
            insulation: None,
            gap_mm: None,
            facing: Some(FacingSaid {
                of: Facing::Brick,
                thickness_mm: None,
                kg_m2: None,
                frame: None,
            }),
            source: Source::Assumption {
                reason: "test".into(),
            },
        });
        let m = made(p);
        lay(p, &m, &Origin::new(1, "walls.set"));
    });
    // The bricks stand before the wall: beside its axis by more than half of it.
    let is_brick = |l: &Load| {
        let Load::Line { a, b, from, .. } = l else {
            return false;
        };
        let wall = faced
            .arch
            .walls
            .iter()
            .find(|w| Some(w.id.as_str()) == from.as_deref());
        wall.is_some_and(|w| match a.1 == b.1 {
            true => (a.1 .0 - w.a.1 .0).abs() > 150,
            false => (a.0 .0 - w.a.0 .0).abs() > 150,
        })
    };
    let storey = |i: usize| -> f64 {
        let level = &faced.levels[i].id;
        let mine = |l: &&Load| {
            let wall = faced
                .arch
                .walls
                .iter()
                .find(|w| Some(w.id.as_str()) == l.from());
            is_brick(l) && wall.is_some_and(|w| &w.level == level)
        };
        let all = faced.loads.cases.iter().flat_map(|c| &c.loads);
        all.filter(mine).map(Load::kn).sum::<f64>() * 0.9 * 1.3 / 9.81
    };
    let (lower, upper) = (storey(0), storey(1));
    assert!(lower > 10.0 && upper > 10.0, "{lower} {upper}");
    let got = at_levels(&faced, is_brick);
    let at = |z: f64| got.iter().find(|l| l.0 == z).unwrap().1;
    assert!((at(3100.0) - (lower + upper) / 2.0).abs() < 1e-6, "{got:?}");
    assert!((at(6200.0) - upper / 2.0).abs() < 1e-6, "{got:?}");
}

/// A house whose columns are thin but for the two in the middle, with their piles in rock: a push
/// turns it round those before it sways, and the summary says so.
#[test]
fn a_house_held_by_its_middle_turns_first() {
    let norms = package("sp-ru").unwrap();
    let sways = |change: &dyn Fn(&mut Project)| {
        let r = analyse(&sample("house-a", change), norms).unwrap();
        (r.results.summary.sways.unwrap(), r.modal)
    };
    let (plain, _) = sways(&|_| ());
    let (turning, modal) = sways(&|p| {
        let of = |id: &SecId| p.lib.sections.iter().position(|s| &s.id == id).unwrap();
        let thin = of(&p.structure.columns[0].section);
        let mut strong = p.lib.sections[thin].clone();
        strong.id = SecId::new(9);
        (strong.b_mm, strong.h_mm) = (Mm(700), Mm(700));
        let s = &mut p.lib.sections[thin];
        (s.b_mm, s.h_mm) = (Mm(150), Mm(150));
        let middle = |id: &ColId| ["col-6", "col-7"].contains(&id.as_str());
        for c in p.structure.columns.iter_mut().filter(|c| middle(&c.id)) {
            c.section = strong.id.clone();
        }
        p.lib.sections.push(strong);
        for q in &mut p.structure.piles {
            if q.column.as_ref().is_some_and(middle) {
                q.k_v_kn_per_mm.value.0 *= 50.0;
                q.k_h_kn_per_mm.value.0 *= 50.0;
            }
        }
    });
    assert!(!plain.twists_first && plain.twist.mode > 2, "{plain:?}");
    assert!(turning.twists_first, "{turning:?}");
    assert_eq!(turning.twist.mode, 1);
    assert!(modal.modes[0].twists() && modal.modes[0].twist_pct.0 > 50.0);
}
