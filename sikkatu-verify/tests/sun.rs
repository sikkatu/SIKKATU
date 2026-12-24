// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sun in the rooms of the samples (PR 3.19) against an independent program
//! (`tests/sun/hours.json`), and when the check speaks: a house in Russia whose place and
//! north are known, with fewer sunny rooms than the norm wants.

use serde_json::Value;
use sikkatu_model::{Code, Deg, Fact, Hemisphere, Lang, Project, Severity, Source, UtmOrigin};
use sikkatu_verify::plan::{sun_sentence, PlanNorms};
use sikkatu_verify::plan_issues;
use sikkatu_verify::sun::{house_sun, HouseSun, SunNorm};

fn read(path: &str) -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/");
    std::fs::read_to_string(format!("{root}{path}")).unwrap()
}

fn norm() -> SunNorm {
    PlanNorms::of_project(&house("house-a", 0.0, 0.0, 0.0))
        .sun
        .unwrap()
}

/// A sample put at a place, true north `north` degrees from the Y axis.
fn house(name: &str, lat: f64, lon: f64, north: f64) -> Project {
    let mut p: Project =
        sikkatu_model::from_json_str(&read(&format!("fixtures/{name}/project.json"))).unwrap();
    let source = || Source::Assumption {
        reason: "a test".into(),
    };
    let u = sikkatu_geom::utm::forward(lat, lon);
    p.site.utm_origin = Some(Fact::new(
        UtmOrigin {
            zone: u.zone,
            hemisphere: if u.south {
                Hemisphere::S
            } else {
                Hemisphere::N
            },
            east_mm: (u.east_m * 1000.0).round() as i64,
            north_mm: (u.north_m * 1000.0).round() as i64,
            grid_angle_deg: Default::default(),
        },
        source(),
    ));
    p.site.north_angle_deg = Some(Fact::new(Deg(north), source()));
    p.brief.lang = Some(Lang::Ru);
    p
}

fn sun(p: &Project) -> Option<HouseSun> {
    house_sun(p, &norm())
}

#[test]
fn the_hours_are_those_of_an_independent_program() {
    let all: Value = serde_json::from_str(&read("sun/hours.json")).unwrap();
    let mut seen = 0;
    for c in all["houses"].as_array().unwrap() {
        let num = |key: &str| c[key].as_f64().unwrap();
        let name = c["house"].as_str().unwrap();
        let p = house(name, num("lat"), num("lon"), num("north_deg"));
        let s = sun(&p).unwrap();
        let day = c["day"].as_str().unwrap();
        assert!(day.ends_with(&format!("-{:02}-{:02}", s.zone.month, s.zone.day)));
        let want = c["minutes"].as_object().unwrap();
        assert_eq!(s.rooms.len(), want.len());
        for r in &s.rooms {
            let w = want[r.id.as_str()].as_i64().unwrap();
            assert!((r.minutes - w).abs() <= 5, "{c} {}: {}", r.id, r.minutes);
            seen += 1;
        }
    }
    assert!(seen >= 30, "{seen} rooms");
}

/// The numbers of the norm by latitude and by the number of rooms, and both of its ways to
/// be met: the rooms it wants with the whole time, or more rooms with a shorter one.
#[test]
fn what_the_norm_wants() {
    let n = norm();
    let of = |lat: f64| {
        let z = n.zones.iter().find(|z| lat >= z.from_lat).unwrap();
        (z.month, z.day, z.minutes, z.minutes_more, z.edge_minutes)
    };
    assert_eq!(of(68.9), (4, 22, 150, 120, 90));
    assert_eq!(of(58.0), (4, 22, 150, 120, 90));
    assert_eq!(of(55.7), (4, 22, 120, 90, 60));
    assert_eq!(of(43.6), (2, 22, 90, 90, 60));
    let mut s = sun(&house("house-a", 55.7, 37.6, 0.0)).unwrap();
    assert_eq!((s.rooms.len(), s.home.rooms, s.home.rooms_more), (4, 2, 3));
    for (minutes, enough) in [
        ([120, 120, 0, 0], true),
        ([500, 119, 0, 0], false),
        ([500, 100, 90, 0], true),
        ([500, 100, 89, 0], false),
    ] {
        for (r, m) in s.rooms.iter_mut().zip(minutes) {
            r.minutes = m;
        }
        assert_eq!(s.enough(), enough, "{minutes:?}");
    }
}

#[test]
fn only_a_house_in_russia_whose_place_and_north_are_known_is_judged() {
    let p = house("house-a", 55.7, 37.6, 0.0);
    assert!(sun(&p).is_some());
    // Its words say the hours.
    let _lang = sikkatu_model::lang::Scope::enter(Lang::En);
    let words = sun_sentence(&p).unwrap();
    assert!(
        words.contains("22 April") && words.contains("11 h 5 min"),
        "{words}"
    );
    let without = |change: fn(&mut Project)| {
        let mut q = p.clone();
        change(&mut q);
        assert!(sun(&q).is_none());
        assert!(sun_sentence(&q).is_none());
        assert!(!plan_issues(&q).1.contains_key("sunny_rooms"));
    };
    without(|q| q.site.utm_origin = None);
    without(|q| q.site.north_angle_deg = None);
    without(|q| q.design_settings.country = Some("kz".into()));
    // In the rectangle of the country, but nobody there speaks its language.
    without(|q| q.brief.lang = Some(Lang::En));
    let mut q = p.clone();
    q.brief.lang = Some(Lang::En);
    q.design_settings.country = Some("ru".into());
    assert!(sun(&q).is_some());
    assert!(sun(&house("house-a", 8.6, 98.4, 0.0)).is_none());
}

/// A house whose eaves keep the sun out gets a warning with the hours of each room.
#[test]
fn a_house_without_sun_is_told() {
    let mut p = house("house-a", 55.7, 37.6, 0.0);
    assert!(!plan_issues(&p).0.iter().any(|i| i.code == Code::PlanNoSun));
    let slope = |y: i64| 6148 + (y - 3400) * 734 / 8400;
    for (q, (x, y)) in p.arch.roofs[0].planes[0].points.iter_mut().zip([
        (-30_000, -30_000),
        (45_000, -30_000),
        (45_000, 45_000),
        (-30_000, 45_000),
    ]) {
        *q = sikkatu_model::Xyz::new(x, y, slope(y));
    }
    let (issues, stats) = plan_issues(&p);
    let i = issues.iter().find(|i| i.code == Code::PlanNoSun).unwrap();
    assert_eq!(i.severity, Severity::Warning);
    assert_eq!(i.ids.len(), 4);
    assert_eq!(stats["sunny_rooms"], 0.0);
}
