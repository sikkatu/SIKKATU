// SPDX-License-Identifier: AGPL-3.0-or-later
//! The heavy things of the user among the loads (PR 4.8): a tank, a stove or a piano where
//! it stands, panels and plants over the whole roof. Each comes into `lc-2` once and goes
//! down to the foundation whole, in the loads the house is analysed under and in those its
//! piles are chosen for.

use std::num::NonZeroU64;
use std::path::PathBuf;

use sikkatu_model::things::Nowhere;
use sikkatu_model::{
    from_json_str, Fact, Load, LoadPer, LoadWhat, Loads, Mm, Project, Real, RoofKind, Source,
    SpcId, ThingKind, Xy,
};
use sikkatu_struct::{
    blank, build_loads, derive, homeless, place_of, sized, thing_name, way_down, NoLoads, Refused,
    Report,
};

const G: f64 = 9.81;

fn house(name: &str) -> Project {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
    let text = std::fs::read_to_string(dir.join(name).join("project.json")).unwrap();
    from_json_str(&text).unwrap()
}

fn words() -> Source {
    Source::User {
        op: NonZeroU64::new(3).unwrap(),
        quote: "a tank of a ton under the roof".into(),
    }
}

/// A thing of `kg` on a square of `side`: in a room, or on the roof without one.
fn put(p: &mut Project, kg: f64, side: i64, room: Option<u64>) {
    let mut t = blank(p, ThingKind::WaterTank, words());
    (t.mass_kg, t.size_mm) = sized(kg, [side, side, 1500]);
    t.room = room.map(SpcId::new);
    t.on_roof = room.is_none();
    p.design_settings.things.get_or_insert_default().push(t);
}

fn over_the_roof(p: &mut Project, kind: ThingKind) {
    let t = blank(p, kind, words());
    p.design_settings.things.get_or_insert_default().push(t);
}

/// The kilonewtons of `what` in a case.
fn of(l: &Loads, case: usize, what: LoadWhat) -> f64 {
    let all = l.cases[case].loads.iter().filter(|x| x.what() == what);
    all.map(Load::kn).sum()
}

fn on_piles(p: &Project, l: &Loads) -> f64 {
    let way = way_down(p, l);
    p.structure
        .piles
        .iter()
        .map(|q| way.kn(q.id.as_str()))
        .sum()
}

fn on_columns(p: &Project, l: &Loads) -> f64 {
    let way = way_down(p, l);
    p.structure
        .columns
        .iter()
        .map(|c| way.kn(c.id.as_str()))
        .sum()
}

/// A tank of a ton upstairs: its weight over the place it covers, on the slab under the room,
/// and on the piles all of it. On the floor that lies on the ground it loads the ground.
#[test]
fn a_tank_comes_down_to_the_piles() {
    // house-a: a bathroom upstairs and the one under it, whose floor lies on the ground;
    // house-b: a bathroom upstairs and one on the raft.
    for (name, up, down) in [("house-a", 9, 4), ("house-b", 12, 4)] {
        let bare = house(name);
        let (was, before) = build_loads(&bare, 1).unwrap();
        assert_eq!(of(&was, 1, LoadWhat::Thing), 0.0);
        let mut p = bare.clone();
        put(&mut p, 1030.0, 1100, Some(up));
        let (l, _) = build_loads(&p, 1).unwrap();
        let kn = 1030.0 * G / 1000.0;
        assert!((of(&l, 1, LoadWhat::Thing) - kn).abs() < 2e-3, "{name}");
        for case in [0, 2, 3, 4] {
            assert_eq!(l.cases[case].loads, was.cases[case].loads, "{name}");
        }
        assert!(
            (on_piles(&p, &l) - on_piles(&bare, &was) - kn).abs() < 0.01,
            "{name}"
        );
        let more = l.house_t.unwrap().0 - was.house_t.unwrap().0;
        assert!(
            (more - 1.03).abs() < 0.11,
            "{name}: the house is {more} t heavier"
        );

        // The number says who said it, of what thing, and presses as a tank does.
        let values = l.cases[1]
            .values
            .iter()
            .filter(|v| v.what == LoadWhat::Thing);
        let v = values.collect::<Vec<_>>();
        assert_eq!(v.len(), 1, "{name}");
        assert_eq!(
            (v[0].of.as_slice(), v[0].per),
            (&["thg-1".to_string()][..], LoadPer::Plan)
        );
        assert!(
            (v[0].value.0 - kn / 1.21).abs() < 0.01,
            "{name}: {}",
            v[0].value.0
        );
        assert!(v[0].text.contains("1030") && v[0].source.contains("a tank of a ton"));

        // The same on the ground floor.
        let mut p = bare.clone();
        put(&mut p, 1030.0, 1100, Some(down));
        let (l, report) = build_loads(&p, 1).unwrap();
        let on_ground = report.ground_kn - before.ground_kn;
        if name == "house-a" {
            assert!((on_ground - kn).abs() < 0.11, "{on_ground}");
            assert_eq!(l.cases[1].loads, was.cases[1].loads);
        } else {
            assert!((of(&l, 1, LoadWhat::Thing) - kn).abs() < 2e-3);
            assert!((on_piles(&p, &l) - on_piles(&bare, &was) - kn).abs() < 0.01);
        }
    }
}

/// Two in one room stand apart; the place the user has said is the place it presses on.
#[test]
fn a_thing_presses_where_it_stands() {
    let mut p = house("house-a");
    put(&mut p, 1000.0, 1000, Some(9));
    put(&mut p, 500.0, 800, Some(9));
    p.design_settings.things.as_mut().unwrap()[1].at = Some(Xy::new(12100, 10700));
    let (l, _) = build_loads(&p, 1).unwrap();
    let areas: Vec<(&[Xy], f64)> = l.cases[1]
        .loads
        .iter()
        .filter_map(|x| match x {
            Load::Area {
                what: LoadWhat::Thing,
                contour,
                kpa,
                ..
            } => Some((&contour[..], kpa.0)),
            _ => None,
        })
        .collect();
    assert_eq!(areas.len(), 2);
    // The middle of the room, and the corner.
    let mid = |c: &[Xy]| {
        let n = c.len() as i64;
        let sum = c.iter().fold((0, 0), |s, q| (s.0 + q.0 .0, s.1 + q.1 .0));
        (sum.0 / n, sum.1 / n)
    };
    assert_eq!(mid(areas[1].0), (12100, 10700));
    assert!((areas[0].1 - 9.81).abs() < 1e-9 && (areas[1].1 - 500.0 * G / 640.0).abs() < 1e-3);
}

/// The panels lie on the slopes and come down with the covering: 15 kg by the square metre of
/// the slope. Where only the brief speaks of them they weigh the same.
#[test]
fn panels_lie_on_the_slopes() {
    let bare = house("house-b");
    let covering = |l: &Loads| {
        let of = l.cases[2]
            .values
            .iter()
            .filter(|v| v.what == LoadWhat::Roof);
        of.map(|v| v.value.0).next().unwrap()
    };
    let mut said = bare.clone();
    over_the_roof(&mut said, ThingKind::SolarPanels);
    let mut wished = bare.clone();
    wished.brief.features = vec![Fact::new("solar_panels".into(), words())];
    let (l, _) = build_loads(&said, 1).unwrap();
    let share = of(&l, 1, LoadWhat::Thing) / of(&l, 2, LoadWhat::Roof);
    assert!(
        (share - 15.0 * G / 1000.0 / covering(&l)).abs() < 1e-3,
        "{share}"
    );
    let values: Vec<_> = l.cases[1]
        .values
        .iter()
        .filter(|v| v.what == LoadWhat::Thing)
        .collect();
    let of_both: Vec<&[String]> = values.iter().map(|v| v.of.as_slice()).collect();
    assert_eq!(of_both, [["rof-1", "rof-2"]]);
    assert!(values
        .iter()
        .all(|v| v.per == LoadPer::Slope && v.text.contains("15")));
    assert_eq!(build_loads(&wished, 1).unwrap().0.cases, l.cases);
    // Said and wished for, they lie there once.
    said.brief.features = wished.brief.features.clone();
    assert_eq!(build_loads(&said, 1).unwrap().0.cases, l.cases);
    // The user has weighed them.
    said.design_settings.things.as_mut().unwrap()[0].kg_m2 = Some(Real(30.0));
    let (twice, _) = build_loads(&said, 1).unwrap();
    let ratio = of(&twice, 1, LoadWhat::Thing) / of(&l, 1, LoadWhat::Thing);
    assert!((ratio - 2.0).abs() < 1e-3, "{ratio}");
    // Plants need a flat roof.
    over_the_roof(&mut said, ThingKind::GreenRoof);
    assert_eq!(
        build_loads(&said, 1).unwrap_err(),
        NoLoads::NoPlace(vec![("thg-2".into(), Nowhere::Pitched)])
    );
}

/// House A under a flat roof and without its frame.
fn flat() -> Project {
    let mut p = house("house-a");
    p.structure = Default::default();
    p.loads = Default::default();
    p.lib.sections.clear();
    let roof = &mut p.arch.roofs[0];
    roof.kind = RoofKind::Flat;
    for q in &mut roof.planes[0].points {
        q.2 = Mm(6200);
    }
    p
}

fn frame(p: &Project) -> (Project, Report) {
    derive(p, place_of(p).country, 7).unwrap_or_else(|e| panic!("{e:?}"))
}

/// The preliminary load on the columns: what the piles are chosen for.
fn chosen_for(r: &Report) -> f64 {
    r.under.iter().map(|u| u.load_kn).sum()
}

/// A tank of a ton and a half on a flat roof and grass over it: the frame is made for them,
/// the piles are chosen for them, and the loads built on that frame hold the same.
#[test]
fn a_flat_roof_carries_a_tank_and_grass() {
    let bare = flat();
    let (without, chosen) = frame(&bare);
    let was = build_loads(&without, 1).unwrap().0;
    let mut p = bare.clone();
    put(&mut p, 1500.0, 1200, None);
    over_the_roof(&mut p, ThingKind::GreenRoof);
    assert_eq!(homeless(&p), []);
    let (with, more) = frame(&p);
    let l = build_loads(&with, 1).unwrap().0;
    // 1.5 t, and 170 kg/m2 on 10.8 x 8.4 m of the roof.
    let roof = 10.8 * 8.4;
    let kn = 1500.0 * G / 1000.0 + 170.0 * G / 1000.0 * roof;
    let got = of(&l, 1, LoadWhat::Thing);
    assert!((got / kn - 1.0).abs() < 0.03, "{got} for {kn}");
    let on = on_columns(&with, &l) - on_columns(&without, &was);
    assert!(
        on > got * 0.99,
        "{on} for {got}: a heavier frame may add to it"
    );
    let first = chosen_for(&more) - chosen_for(&chosen);
    assert!((first / on - 1.0).abs() < 0.05, "{first} for {on}");
    // On the slab over the largest room upstairs, its hall of 3.6 x 7.2 m.
    let tank = l.cases[1].loads.iter().find_map(|x| match x {
        Load::Area {
            what: LoadWhat::Thing,
            from: Some(id),
            on,
            ..
        } if id == "thg-1" => Some(on),
        _ => None,
    });
    let slab = with
        .structure
        .slabs
        .iter()
        .find(|s| s.id.as_str() == tank.unwrap())
        .unwrap();
    assert_eq!(slab.kind, sikkatu_model::SlabKind::Roof);
}

/// Things that find no place stop the frame and the loads, each with its reason.
#[test]
fn a_thing_without_a_place() {
    let gone = |p: &Project| match derive(p, place_of(p).country, 7) {
        Err(Refused::NoPlace(v)) => v,
        other => panic!("{:?}", other.map(|x| x.1)),
    };
    // A room the plan does not have.
    let mut p = house("house-a");
    put(&mut p, 1000.0, 1000, Some(77));
    let no_room = vec![("thg-1".to_string(), Nowhere::NoRoom)];
    assert_eq!(gone(&p), no_room);
    assert_eq!(build_loads(&p, 1).unwrap_err(), NoLoads::NoPlace(no_room));
    // Larger than its room; on a roof whose rafters carry no tank.
    let mut p = house("house-a");
    put(&mut p, 1000.0, 3500, Some(9));
    put(&mut p, 1000.0, 1000, None);
    let lost = [
        ("thg-1".into(), Nowhere::NoSpace),
        ("thg-2".into(), Nowhere::Pitched),
    ];
    assert_eq!(gone(&p), lost);
}

/// A thing is called as the user calls it, else by the word for its kind.
#[test]
fn a_thing_has_a_name() {
    let mut p = house("house-a");
    put(&mut p, 1000.0, 1000, Some(9));
    let t = &mut p.design_settings.things.as_mut().unwrap()[0];
    assert!(!thing_name(t).is_empty());
    t.name = Some("the tank of the garden".into());
    assert_eq!(thing_name(t), "the tank of the garden");
}
