// SPDX-License-Identifier: AGPL-3.0-or-later
//! Narrow plots and refusals (PR 3.19): a long house where one of the usual proportions has
//! no place; after a refusal the changes that give a house, each of which does give one when
//! the brief is changed so; what is said when nothing helps.

use serde_json::Value;
use sikkatu_model::units::Real;
use sikkatu_model::{
    Adjacency, AdjacencyRule, Brief, Fact, Mm, ProgramLevel, Project, RoomKind, Site, Source,
    Timestamp, Title, Uuid, Xy,
};
use sikkatu_plan::ways::{Changed, Way};
use sikkatu_plan::{generate, Failure, NoCandidate, Options};
use sikkatu_verify::plan::plan_texts;

fn project(name: &str) -> Project {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/briefs/");
    let text = std::fs::read_to_string(format!("{path}{name}.brief.json")).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    let mut p = Project::new(
        Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        Title::parse(name).unwrap(),
        Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
    );
    p.site = serde_json::from_value::<Site>(v["site"].clone()).unwrap();
    p.brief = serde_json::from_value::<Brief>(v["brief"].clone()).unwrap();
    p
}

fn said() -> Source {
    Source::User {
        op: std::num::NonZeroU64::new(1).unwrap(),
        quote: "x".into(),
    }
}

/// b01 on a plot `w` by `d` metres: one storey, setbacks of 2 m nobody named.
fn on_plot(w: i64, d: i64, area_m2: f64, storeys: u8) -> Project {
    let mut p = project("b01");
    p.site.boundary.as_mut().unwrap().value = vec![
        Xy::new(0, 0),
        Xy::new(w * 1000, 0),
        Xy::new(w * 1000, d * 1000),
        Xy::new(0, d * 1000),
    ];
    p.brief.total_area_m2 = Some(Fact::new(Real(area_m2), said()));
    p.brief.levels_count = Some(Fact::new(storeys, said()));
    p
}

fn refused(p: &Project, o: &Options) -> NoCandidate {
    match generate(p, o) {
        Err(Failure::NoCandidate(n)) => *n,
        Err(e) => panic!("{e:?}"),
        Ok(g) => panic!("{} variants", g.candidates.len()),
    }
}

/// The brief of `p` with the change `c` as a user would have it written down.
fn changed(p: &mut Project, c: &Changed) {
    let room = |v: &Value| v.as_str().unwrap().to_string();
    match c.what {
        "area" => {
            p.brief.total_area_m2 = Some(Fact::new(Real(c.value.as_f64().unwrap()), said()));
        }
        "storeys" => {
            p.brief.levels_count = Some(Fact::new(c.value.as_u64().unwrap() as u8, said()));
            for r in &mut p.brief.program {
                if matches!(r.level, ProgramLevel::Index(i) if u64::from(i) >= c.value.as_u64().unwrap())
                {
                    r.level = serde_json::from_value(serde_json::json!("any")).unwrap();
                }
            }
        }
        "setbacks" => {
            let all = c.value.as_array().unwrap().iter();
            p.site.setbacks = Some(Fact::new(
                all.map(|v| Mm(v.as_i64().unwrap())).collect(),
                said(),
            ));
        }
        "neighbours" => {
            let two = [room(&c.value[0]), room(&c.value[1])];
            for r in &mut p.brief.program {
                if two.contains(&r.id.to_string()) {
                    let other = |id: &sikkatu_model::SpcId| two.contains(&id.to_string());
                    r.adjacent
                        .retain(|a| a.rel != AdjacencyRule::Must || !other(&a.to));
                    r.ensuite_of = r.ensuite_of.take().filter(|b| !other(b));
                }
            }
        }
        "storey" => {
            let id = room(&c.value["room"]);
            let r = p.brief.program.iter_mut().find(|r| r.id.as_str() == id);
            let l = c.value["storey"].as_u64().unwrap() as u8 - 1;
            r.unwrap().level = ProgramLevel::Index(l);
        }
        other => panic!("{other}"),
    }
}

/// Every way of a refusal does give a house, of the size it names, by the same call.
fn each_way_gives_a_house(p: &Project, o: &Options, ways: &[Way]) {
    for w in ways {
        let mut q = p.clone();
        for c in &w.changes {
            changed(&mut q, c);
        }
        let g = generate(&q, o).unwrap_or_else(|e| panic!("{}: {e:?}", w.text));
        let c = &g.candidates[0];
        let [x0, y0, x1, y1] = c.footprint;
        assert_eq!(
            (x1 - x0, y1 - y0, c.levels.len()),
            (w.house.w_mm, w.house.d_mm, w.house.storeys),
            "{}",
            w.text
        );
    }
}

fn whats(w: &Way) -> Vec<&'static str> {
    w.changes.iter().map(|c| c.what).collect()
}

/// A plot 9 m wide with 2 m on both sides leaves 5 m: a house of 140 m² in two storeys is
/// narrow and long there, and its explanation says so. On a wide plot the same brief gives
/// a house of the usual proportions.
#[test]
fn a_narrow_plot_gets_a_long_house() {
    let ratio = |f: [i64; 4]| {
        let (w, d) = ((f[2] - f[0]) as f64, (f[3] - f[1]) as f64);
        w.max(d) / w.min(d)
    };
    let word = plan_texts().long_house.split("{ratio}").next().unwrap();
    let g = generate(&on_plot(9, 24, 140.0, 2), &Options::default()).unwrap();
    assert!(!g.candidates.is_empty());
    for c in &g.candidates {
        let r = ratio(c.footprint);
        assert!(r > 2.5 && r <= 4.5, "{}: {r}", c.id);
        assert!(c.footprint[0] >= 2000 && c.footprint[2] <= 7000, "{}", c.id);
        assert!(c.explain.contains(word), "{}", c.explain);
    }
    let g = generate(&on_plot(20, 24, 140.0, 2), &Options::default()).unwrap();
    for c in &g.candidates {
        assert!(ratio(c.footprint) <= 2.5, "{}", c.id);
        assert!(!c.explain.contains(word), "{}", c.explain);
    }
}

/// The house has a place on the plot but not all of its rooms: the refusal names what
/// helps, with numbers, and all of it is true.
#[test]
fn a_refusal_names_what_helps_and_it_does() {
    let mut p = on_plot(9, 24, 110.0, 1);
    let o = Options {
        budget: Some(300_000),
        ..Options::default()
    };
    let n = refused(&p, &o);
    assert!(!n.ways.is_empty(), "{}", n.told);
    assert!(n.relax.is_empty());
    for w in &n.ways {
        assert!(n.told.contains(&w.text), "{} | {}", n.told, w.text);
    }
    let all: Vec<_> = n.ways.iter().map(whats).collect();
    assert!(all.contains(&vec!["storeys"]), "{all:?}");
    each_way_gives_a_house(&p, &o, &n.ways);
    // The setbacks nobody named come first, and the text says whose number that was.
    let assumed = plan_texts()
        .ways
        .setbacks_assumed
        .split(": ")
        .nth(1)
        .unwrap();
    let tail = assumed.split("{was}").nth(1).unwrap();
    assert_eq!(all[0], ["setbacks"], "{}", n.told);
    assert!(n.ways[0].text.contains(tail), "{}", n.ways[0].text);
    // Those the user named are not questioned but last, and with other words.
    p.site.setbacks.as_mut().unwrap().source = said();
    let n = refused(&p, &o);
    let all: Vec<_> = n.ways.iter().map(whats).collect();
    assert_ne!(all[0], ["setbacks"], "{}", n.told);
    assert!(!n.told.contains(tail), "{}", n.told);
}

/// Five bedrooms and a carport on 8 by 10 m of land (b07): no single change helps, two at
/// once do.
#[test]
fn two_changes_at_once_when_one_is_not_enough() {
    let p = project("b07");
    let o = Options::default();
    let n = refused(&p, &o);
    assert!(!n.ways.is_empty(), "{}", n.told);
    assert!(n.ways.iter().all(|w| w.changes.len() == 2), "{}", n.told);
    each_way_gives_a_house(&p, &o, &n.ways);
}

/// Rooms the brief binds on different storeys: one goes to the storey of the other, or they
/// are not bound.
#[test]
fn bound_rooms_on_two_storeys_come_together() {
    let mut p = project("b09");
    let at = |p: &Project, k: RoomKind| p.brief.program.iter().position(|r| r.kind == k).unwrap();
    let (bed, bath) = (at(&p, RoomKind::Bedroom), at(&p, RoomKind::Bathroom));
    let to = p.brief.program[bed].id.clone();
    p.brief.program[bath].adjacent.push(Adjacency {
        to,
        rel: AdjacencyRule::Must,
        source: said(),
    });
    p.brief.program[bed].level = ProgramLevel::Index(1);
    p.brief.program[bath].level = ProgramLevel::Index(0);
    let o = Options {
        budget: Some(300_000),
        ..Options::default()
    };
    let n = refused(&p, &o);
    let all: Vec<_> = n.ways.iter().map(whats).collect();
    assert!(all.contains(&vec!["storey"]) && all.contains(&vec!["neighbours"]));
    each_way_gives_a_house(&p, &o, &n.ways);
}

/// A plot no house stands on whatever is changed: the refusal says what was tried. A brief
/// with no plot has nothing to try.
#[test]
fn nothing_helps() {
    let p = on_plot(5, 60, 110.0, 1);
    let o = Options {
        budget: Some(100_000),
        ..Options::default()
    };
    let n = refused(&p, &o);
    assert!(n.ways.is_empty(), "{}", n.told);
    assert!(!n.relax.is_empty());
    let none = plan_texts().ways.none.split("{list}").next().unwrap();
    assert!(n.told.contains(none), "{}", n.told);
    let mut p = p;
    p.site.boundary = None;
    p.site.setbacks = None;
    let n = refused(&p, &o);
    assert!(n.ways.is_empty() && !n.told.contains(none), "{}", n.told);
}
