// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the terraces on the wings of a U bring to the frame (PR 5.7), against sums by hand: the
//! layers of the floor on a slab with falls, people, the parapet, the water that stands there when
//! the drains are stopped, the snow that drifts to the wall of the house and to the parapet. The
//! houses are `tests/rafters/b33.project.json`, in Thailand, and `b32-snow.project.json`, under
//! 2 kPa of snow.

use std::path::PathBuf;

use sikkatu_model::{from_json_str, FixedConcrete, Load, LoadWhat, Loads, Project, Source};
use sikkatu_struct::{build_loads, derive, place_of};

fn house(name: &str) -> Project {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/rafters");
    let text = std::fs::read_to_string(dir.join(format!("{name}.project.json"))).unwrap();
    from_json_str(&text).unwrap()
}

fn loads(p: &Project) -> Loads {
    build_loads(p, 7).unwrap().0
}

/// The slabs under the terraces.
fn low(p: &Project) -> Vec<String> {
    let all = p.structure.slabs.iter().filter(|s| s.drop_mm.0 > 0);
    all.map(|s| s.id.to_string()).collect()
}

/// What lies on these slabs of this kind, one load by one: kPa and the area, m².
fn on(l: &Loads, slabs: &[String], what: LoadWhat) -> Vec<(f64, f64)> {
    let all = l.cases.iter().flat_map(|c| &c.loads);
    let of = |x: &Load| match x {
        Load::Area {
            on, kpa, contour, ..
        } if x.what() == what && slabs.contains(on) => {
            let ring = sikkatu_model::units::poly(contour);
            Some((kpa.0, ring.area() as f64 / 1e6))
        }
        _ => None,
    };
    all.filter_map(of).collect()
}

fn near(got: f64, want: f64, by: f64) {
    assert!((got - want).abs() <= by, "{got} for {want}");
}

/// How far a point is from the nearest of these, the longer of the two ways along the axes: the
/// falls of the screed rise so from its drains. The mean of it over a rectangle, on a lattice.
fn mean_way([x0, y0, x1, y1]: [i64; 4], drains: &[(i64, i64)]) -> f64 {
    const STEP: i64 = 20;
    let (mut sum, mut n) = (0, 0);
    for x in (x0 + STEP / 2..x1).step_by(STEP as usize) {
        for y in (y0 + STEP / 2..y1).step_by(STEP as usize) {
            let way = |d: &(i64, i64)| (x - d.0).abs().max((y - d.1).abs());
            sum += drains.iter().map(way).min().unwrap();
            n += 1;
        }
    }
    sum as f64 / n as f64
}

/// Each wing in Thailand is 3.6 by 4.2 m by its axes, with one outlet through the parapet 0.6 m
/// from its corner. The screed rises from it by 2 % to 3.6 m away: 30 to 102 mm. The mean way to
/// the outlet is 35.028 m³ over 15.12 m², 2.317 m: 2 x 3.6³ / 3 over the square on one side of it,
/// 6.48 x 0.6 + 0.6³ / 6 over the strip on the other.
#[test]
fn what_lies_on_a_terrace_in_a_warm_country() {
    let p = house("b33");
    let (l, slabs) = (loads(&p), low(&p));
    assert_eq!(slabs.len(), 2);
    let way = mean_way([8000, 17_900, 11_600, 22_100], &[(8000, 18_500)]);
    near(way, 35.028 / 15.12 * 1000.0, 1.0);
    // Screed of 2000 kg/m³, the waterproofing 10 kg/m², the mat 2, tiles on 60 mm of mortar 125.
    let kg = 2000.0 * (0.030 + 0.02 * 35.028 / 15.12) + 10.0 + 2.0 + 125.0;
    let of = |what| on(&l, &slabs, what);
    for (what, kpa) in [
        (LoadWhat::Floor, kg * 9.81 / 1000.0),
        (LoadWhat::Ceiling, 0.245),
        (LoadWhat::Frame, 0.130 * 24.525),
        (LoadWhat::People, 2.0),
        // Up to the foot of the overflow, 50 mm over the outlet, and 50 mm more.
        (LoadWhat::Water, 9.81 * 0.100),
    ] {
        let all = of(what);
        assert_eq!(all.len(), 2, "{what:?}");
        for (got, m2) in all {
            near(got, kpa, 0.001);
            near(m2, 3.6 * 4.2, 1e-9);
        }
    }
    assert_eq!(of(LoadWhat::Snow), []);
    // Water stands there or people do: one case in place of the other.
    let case = |what: LoadWhat| {
        let own = |c: &&sikkatu_model::LoadCase| c.loads.iter().any(|x| x.what() == what);
        l.cases.iter().find(own).unwrap()
    };
    let (water, people) = (case(LoadWhat::Water), case(LoadWhat::People));
    assert_eq!(water.instead_of.as_ref(), Some(&people.id));
    near(water.total_kn.0, 2.0 * 15.12 * 0.981, 0.051);
    // The parapet: 120 mm of concrete up to 1220 mm over the storey, from a slab 170 mm under it.
    let line = |x: &&Load| matches!(x, Load::Line { kn_m, .. } if (kn_m[0].0 - 4.091).abs() < 1e-9);
    near(0.120 * 24.525 * 1.390, 4.091, 0.0005);
    let walls = l.cases.iter().flat_map(|c| &c.loads);
    let parapets = walls.filter(|x| x.what() == LoadWhat::Wall).filter(line);
    // Three sides of each.
    assert_eq!(parapets.count(), 6);
}

/// The wings in Russia are 3.9 by 4.2 m, over a hall of 6.9 m under a hip of 25 degrees; the roof
/// begins 3200 mm over the storey, and the paving lies 6 mm over it. SP 20, B.8 with h = 3.194 m:
/// m2 = 0.5 (3.9 / 21)^0.5 = 0.2155, at the wall 1 + (0.3 x 6.9 + 0.2155 x 3.9) / h = 1.9112 of
/// what lies on the ground, at 2 h = 6.388 m from it 1 - 2 m2 = 0.5691. At the parapet, 1.214 m
/// high, 2 h / S0 = 1.214 and one at 2.428 m from it.
#[test]
fn the_snow_on_a_terrace_by_the_house() {
    let p = house("b32-snow");
    let (l, slabs) = (loads(&p), low(&p));
    let ground = 2.0;
    let at_wall = |m: f64| ground * (1.9112 - (1.9112 - 0.5691) * m / 6.388);
    let at_parapet = |m: f64| ground * (1.214 - 0.214 * (m / 2.428).min(1.0));
    let mut seen = 0;
    for x in l.cases.iter().flat_map(|c| &c.loads) {
        let Load::Area {
            on, kpa, contour, ..
        } = x
        else {
            continue;
        };
        if x.what() != LoadWhat::Snow || !slabs.contains(on) {
            continue;
        }
        // The middle of the part, from the wall at 16500 and from the parapets.
        let mid = |of: fn(&sikkatu_model::Xy) -> i64| {
            let v = || contour.iter().map(of);
            (v().min().unwrap() + v().max().unwrap()) as f64 / 2000.0
        };
        let (x, y) = (mid(|q| q.0 .0), mid(|q| q.1 .0));
        let (y0, y1) = if y < 10.0 { (2.1, 6.3) } else { (13.8, 18.0) };
        let far = (20.4 - x).min(y - y0).min(y1 - y);
        let want = at_wall(x - 16.5).max(at_parapet(far)).max(ground);
        near(kpa.0, want, 0.002);
        seen += 1;
    }
    assert!(seen >= 40, "{seen}");
    // The most of it, 0.736 m from the wall, and the least, at the parapet across.
    let all = on(&l, &slabs, LoadWhat::Snow);
    let most = all.iter().map(|x| x.0).fold(0.0, f64::max);
    near(most, 3.513, 0.001);
    // People walk there too: that is a case of its own beside the snow.
    let people = on(&l, &slabs, LoadWhat::People);
    assert!(people.iter().all(|x| x.0 == 2.0));
    near(
        people.iter().map(|x| x.1).sum::<f64>(),
        2.0 * 3.9 * 4.2,
        1e-9,
    );
    // The floor: 5 kg/m² of a barrier, 150 mm of insulation of 35 kg/m³, a screed from 40 mm with
    // its falls to two gullies, 10 of waterproofing, tiles on pedestals 100.
    let drains = [
        (
            [16_500, 2100, 20_400, 6300],
            [(17_200, 4800), (19_750, 3650)],
        ),
        (
            [16_500, 13_800, 20_400, 18_000],
            [(17_200, 14_450), (17_200, 17_350)],
        ),
    ];
    let mut floors: Vec<f64> = on(&l, &slabs, LoadWhat::Floor)
        .iter()
        .map(|x| x.0)
        .collect();
    floors.dedup();
    assert_eq!(floors.len(), 2);
    for (got, (field, to)) in floors.into_iter().zip(drains) {
        let mm = 40.0 + 0.02 * mean_way(field, &to);
        let kg = 5.0 + 5.25 + 2000.0 * mm / 1000.0 + 10.0 + 100.0;
        near(got, kg * 9.81 / 1000.0, 0.004);
    }
}

/// The parapets are poured in one with their slabs, so they are of the concrete of the frame: what
/// a person chooses after the plan is made comes to them too, and nothing is left of what they were
/// of before (PR 5.5).
#[test]
fn parapets_are_of_the_concrete_of_the_frame() {
    for name in ["b33", "b32-snow"] {
        let of = |p: &Project| -> Vec<(String, String)> {
            let class = |id: &sikkatu_model::MatId| {
                let m = p.lib.materials.iter().find(|m| m.id == *id);
                m.unwrap().norm_class.clone()
            };
            let types = p.lib.wall_types.iter();
            types
                .map(|t| (t.name.clone(), class(&t.material)))
                .collect()
        };
        let mut p = house(name);
        let slab = |p: &Project| p.structure.slabs[0].material.clone();
        let parapet = |p: &Project| {
            let own = p.lib.wall_types.iter().find(|t| t.core_out_mm.is_some());
            own.unwrap().material.clone()
        };
        assert_eq!(parapet(&p), slab(&p), "{name}");
        let (was, count) = (of(&p), p.lib.materials.len());
        assert_eq!(was[2].1, "B25", "{name}");
        p.design_settings.concrete = Some(FixedConcrete {
            grade: "B30".into(),
            class: "B30".into(),
            source: Source::Assumption {
                reason: "a test".into(),
            },
        });
        let (q, _) = derive(&p, place_of(&p).country, 9).unwrap();
        assert_eq!(parapet(&q), slab(&q), "{name}");
        let now = of(&q);
        assert_eq!(now[2].1, "B30", "{name}");
        assert_eq!((&now[..2], count), (&was[..2], q.lib.materials.len()));
        // And back, with the numbers they had.
        let mut back = q.clone();
        back.design_settings.concrete = None;
        let (back, _) = derive(&back, place_of(&back).country, 11).unwrap();
        assert_eq!((of(&back), parapet(&back)), (was, slab(&back)), "{name}");
    }
}
