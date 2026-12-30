// SPDX-License-Identifier: AGPL-3.0-or-later
//! The second count of the loads (PR 5.8): what it finds that parts of `house-a` weigh, against
//! sums by hand, and what it says when the program has lost or doubled one of them.

use std::path::Path;

use sikkatu_model::things::over_roofs;
use sikkatu_model::{from_json_str, Issue, Load, LoadWhat, Project, Source, SpcId, ThingKind};
use sikkatu_struct::{blank, build_loads, sized};
use sikkatu_verify::weighed::{counted, Counted};
use sikkatu_verify::{rules_of, Beside, CheckCtx, Suite, WEIGHTS};

/// The sample with a tank of a tonne in the bathroom upstairs, a piano on the ground floor and
/// panels all over the roof.
fn house() -> Project {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/house-a/project.json");
    let mut p = from_json_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for (kind, kg, room) in [
        (ThingKind::WaterTank, 1000.0, Some(9)),
        (ThingKind::Piano, 250.0, Some(1)),
        (ThingKind::SolarPanels, 0.0, None),
    ] {
        let reason = "test".into();
        let mut t = blank(&mut p, kind, Source::Assumption { reason });
        t.room = room.map(SpcId::new);
        if room.is_some() {
            (t.mass_kg, t.size_mm) = sized(kg, [1100, 1100, 1400]);
        }
        p.design_settings.things.get_or_insert_default().push(t);
    }
    p
}

fn loaded(mut p: Project) -> Project {
    p.loads = build_loads(&p, 1).unwrap().0;
    let next = p.loads.cases.len() as u64 + 1;
    p.meta.next_id.insert("lc".into(), next);
    p
}

fn all(p: &Project) -> Vec<Counted> {
    counted(p, sikkatu_norms::package("sp-ru").unwrap())
}

fn needs(all: &[Counted], what: LoadWhat, of: &str) -> f64 {
    let c = all.iter().find(|c| c.what == what && c.of == of);
    c.unwrap_or_else(|| panic!("{what:?} {of}")).needs
}

/// By hand, a metre of the sums at a time:
/// * the wall: 2.7 m between its columns, 2.9 m from the grade beam to the beam over it, 200 mm of
///   blocks of 600 kg/m3, a window of 1.2 by 1.2 m of 50 kg/m2:
///   (2.7 * 2.9 * 120 - 1.44 * (120 - 50)) * 9.81 / 1000 = 8.23 kN;
/// * the bedroom: 3.0 by 3.6 m, 1.24 kPa of its floor and 1.5 kPa of people: 13.39 and 16.2 kN;
/// * the ceiling under it: 10.8 * 0.245 = 2.65 kN;
/// * the roof: 10.8 by 8.4 m in plan, 734 mm up: 10.8 * 8.432 = 91.07 m2 of slope, with 15 kg/m2 of
///   panels 13.4 kN;
/// * the tank: 9.81 kN; the piano stands on the ground.
#[test]
fn what_parts_of_a_house_weigh_by_hand() {
    let p = house();
    assert_eq!(over_roofs(&p).count(), 1);
    let all = all(&p);
    let near = |what: LoadWhat, of: &str, kn: f64| {
        let has = needs(&all, what, of);
        assert!((has - kn).abs() < 0.01, "{what:?} {of}: {has} for {kn}");
    };
    near(LoadWhat::Wall, "wal-1", 8.2286);
    near(LoadWhat::Floor, "spc-5", 13.392);
    near(LoadWhat::People, "spc-5", 16.2);
    near(LoadWhat::Ceiling, "slb-1", 2.646);
    near(LoadWhat::Thing, "thg-1", 9.81);
    near(LoadWhat::Thing, "thg-2", 0.0);
    near(LoadWhat::Thing, "rof-1", 13.4003);
}

fn said(p: &Project) -> Vec<Issue> {
    let checks = Suite::standard().checks();
    let check = checks.iter().find(|c| c.id() == WEIGHTS).unwrap();
    let rules = rules_of(p).unwrap();
    check
        .run(&CheckCtx::new(p, rules, Beside::default()))
        .issues
}

/// The loads the program builds agree with the count; without the tank, or with twice the floor of
/// a room, they do not, and the answer names what differs with both numbers.
#[test]
fn what_is_lost_or_doubled_is_named() {
    let good = loaded(house());
    assert_eq!(said(&good), []);
    let spoilt = |change: &dyn Fn(&mut Vec<Load>)| -> String {
        let mut p = good.clone();
        change(&mut p.loads.cases[1].loads);
        let kn: f64 = p.loads.cases[1].loads.iter().map(Load::kn).sum();
        p.loads.cases[1].total_kn = sikkatu_model::Real((kn * 10.0).round() / 10.0);
        let found = said(&p);
        assert_eq!(found.len(), 1, "{found:?}");
        found[0].message.clone()
    };
    let words = spoilt(&|loads| loads.retain(|l| l.from() != Some("thg-1")));
    assert!(words.contains("thg-1") && words.contains("9,8"), "{words}");
    let words = spoilt(&|loads| {
        let floor = |l: &&Load| l.what() == LoadWhat::Floor && l.from() == Some("spc-5");
        let more = loads.iter().find(floor).unwrap().clone();
        loads.push(more);
    });
    assert!(words.contains("spc-5") && words.contains("26,8"), "{words}");
}
