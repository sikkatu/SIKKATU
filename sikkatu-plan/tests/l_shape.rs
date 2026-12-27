// SPDX-License-Identifier: AGPL-3.0-or-later
//! Properties of an L-shaped house on random briefs that ask for one (PR 5.7; `proptest`,
//! 1000 briefs, `PROPTEST_CASES` sets another number). A brief has a rectangular plot or one
//! that is an L itself, an entrance, a north, one or two storeys, a kitchen, a living room
//! and three to nine more rooms, a wish for the yard in some and for the roof. For every
//! variant:
//!
//! - the checks `plan` and those of the model find no error;
//! - the outline of `outline` is the box of `footprint` without one of its corners, or all
//!   of the box when a terrace fills the corner; its wings are no narrower and its yard no
//!   smaller than `corner` of `data/plan_weights.json` has them; every storey fills it;
//! - the roof is the one the brief asks for, a hip where it asks for none, over all of the
//!   house and nowhere beyond the plot;
//! - no door to the outside stands under the end of the valley, but one of a hall with no
//!   other wall;
//! - the wishes for the shape are met, and the user is told of the yard and of the pipes.
//!
//! At least half of the briefs give a house with the small searches of the test (`budget`
//! 20 000, beam 12, two outlines).

use std::cell::Cell;
use std::num::NonZeroU64;

use proptest::prelude::*;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use sikkatu_geom::ortho::Rect;
use sikkatu_geom::{Poly, Pt};
use sikkatu_model::catalog::opening_rules;
use sikkatu_model::input::input_issues;
use sikkatu_model::program::{kind_data, plan_rules};
use sikkatu_model::units::{poly, Deg, Mm, Real};
use sikkatu_model::{
    AnyLevel, AreaRange, Fact, Footprint, FootprintShape, OpeningKind, ProgramLevel, ProgramRoom,
    Project, RoofKind, RoofWish, RoofWishKind, RoomKind, Severity, Side, Source, SpcId, Timestamp,
    Title, Uuid, Xy, YardWish,
};
use sikkatu_plan::{generate, Candidate, Failure, Options};
use sikkatu_verify::brief::{wishes, WishStatus};
use sikkatu_verify::layout::{room_sides, wall_line};
use sikkatu_verify::plan_issues;

mod common;
use common::applied;

const MORE: [RoomKind; 9] = [
    RoomKind::Bedroom,
    RoomKind::Bedroom,
    RoomKind::Bathroom,
    RoomKind::Dining,
    RoomKind::Office,
    RoomKind::Toilet,
    RoomKind::Utility,
    RoomKind::Storage,
    RoomKind::Terrace,
];

#[derive(Clone, Debug)]
struct Case {
    levels: u8,
    plot: (i64, i64),
    /// The corner cut out of the plot, as shares of its sides.
    cut: Option<(f64, f64)>,
    setback: i64,
    entry: u8,
    north: f64,
    more: Vec<usize>,
    size: f64,
    yard: Option<YardWish>,
    roof: Option<RoofWishKind>,
}

fn case() -> impl Strategy<Value = Case> {
    let yard = prop_oneof![
        Just(None),
        Just(Some(YardWish::Sun)),
        Just(Some(YardWish::Shade)),
        Just(Some(YardWish::Away)),
    ];
    let roof = prop_oneof![
        Just(None),
        Just(Some(RoofWishKind::Any)),
        Just(Some(RoofWishKind::Hip)),
        Just(Some(RoofWishKind::Gable)),
        Just(Some(RoofWishKind::Shed)),
        Just(Some(RoofWishKind::Flat)),
    ];
    (
        prop_oneof![3 => Just(1u8), 1 => Just(2u8)],
        (200i64..=340, 220i64..=420),
        prop::option::weighted(0.2, (0.25f64..0.5, 0.25f64..0.5)),
        10i64..=30,
        0u8..4,
        0u32..24,
        prop::collection::vec(0usize..MORE.len(), 1..=7),
        90u32..=130,
        (yard, roof),
    )
        .prop_map(
            |(levels, (w, d), cut, sb, entry, north, more, size, (yard, roof))| Case {
                levels,
                plot: (w * 100, d * 100),
                cut,
                setback: sb * 100,
                entry,
                north: f64::from(north) * 15.0,
                more,
                size: f64::from(size) / 100.0,
                yard,
                roof,
            },
        )
}

fn user() -> Source {
    Source::User {
        op: NonZeroU64::new(1).unwrap(),
        quote: "x".into(),
    }
}

fn project(c: &Case) -> Project {
    let mut p = Project::new(
        Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        Title::parse("l").unwrap(),
        Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
    );
    let (w, d) = c.plot;
    let land = match c.cut {
        None => vec![(0, 0), (w, 0), (w, d), (0, d)],
        Some((a, b)) => {
            let of = |v: i64, share: f64| (v as f64 * (1.0 - share) / 100.0) as i64 * 100;
            let (x, y) = (of(w, a), of(d, b));
            vec![(0, 0), (w, 0), (w, y), (x, y), (x, d), (0, d)]
        }
    };
    let n = land.len();
    let land = land.into_iter().map(|(x, y)| Xy::new(x, y)).collect();
    p.site.boundary = Some(Fact::new(land, user()));
    p.site.setbacks = Some(Fact::new(vec![Mm(c.setback); n], user()));
    p.site.north_angle_deg = Some(Fact::new(Deg(c.north), user()));
    p.brief.levels_count = Some(Fact::new(c.levels, user()));
    let side = [Side::N, Side::E, Side::S, Side::W][usize::from(c.entry)];
    p.brief.entry_side = Some(Fact::new(side, user()));
    let always = [
        RoomKind::Living,
        RoomKind::Kitchen,
        RoomKind::Bedroom,
        RoomKind::Bathroom,
    ];
    let kinds = always.into_iter().chain(c.more.iter().map(|&k| MORE[k]));
    let mut sum = 0.0;
    for (i, kind) in kinds.enumerate() {
        let a = kind_data(kind).area_m2;
        if !plan_rules().is_open(kind) {
            sum += a.target;
        }
        p.brief.program.push(ProgramRoom {
            id: SpcId::new(i as u64 + 1),
            kind,
            name: format!("Room {}", i + 1),
            level: ProgramLevel::Any(AnyLevel::Any),
            area_m2: Fact::new(
                AreaRange {
                    min: Real(a.min),
                    target: Real(a.target),
                    max: Real(a.max),
                },
                user(),
            ),
            min_width_mm: None,
            adjacent: Vec::new(),
            daylight: None,
            glazing: None,
            ensuite_of: None,
            double_height: None,
            contour: None,
        });
    }
    let area = (sum * 1.2 * c.size).max(f64::from(c.levels) * 75.0);
    p.brief.total_area_m2 = Some(Fact::new(Real(area), user()));
    p.brief.footprint = Some(Fact::new(
        Footprint {
            max_area_m2: None,
            max_side_mm: None,
            shape: FootprintShape::L,
            yard: c.yard,
        },
        user(),
    ));
    p.brief.roof = c.roof.map(|k| Fact::new(RoofWish::of(k), user()));
    let next = p.brief.program.len() as u64 + 1;
    p.meta.next_id.insert("spc".into(), next);
    p
}

/// What is wrong with the variant `c` of the case `k`, that `q` holds.
fn faults(k: &Case, q: &Project, c: &Candidate) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let (issues, _) = plan_issues(q);
    let model = sikkatu_model::validate(q);
    let errors = issues.iter().chain(&model);
    let errors = errors.filter(|i| i.severity == Severity::Error);
    // plan.apply stamps the origins; this test does not.
    let errors = errors.filter(|i| i.code.as_str() != "origin-missing");
    out.extend(errors.map(|i| i.message.clone()));

    // The outline.
    let [x0, y0, x1, y1] = c.footprint;
    let whole = Rect::new(x0, y0, x1, y1);
    let ring: Vec<Pt> = c.outline.iter().map(|q| Pt::new(q[0], q[1])).collect();
    let rules = sikkatu_plan::weights::base();
    let house = if ring.is_empty() {
        whole.poly()
    } else {
        let inner: Vec<&Pt> = ring
            .iter()
            .filter(|q| x0 < q.x && q.x < x1 && y0 < q.y && q.y < y1)
            .collect();
        if ring.len() != 6 || inner.len() != 1 {
            out.push(format!("an outline {ring:?} in {whole:?}"));
            return out;
        }
        let q = inner[0];
        let far = |a: i64, b: i64, v: i64| (v - a).min(b - v);
        let wing = far(x0, x1, q.x).min(far(y0, y1, q.y));
        // A terrace takes a strip of the yard: what is left is no less than a passage.
        if wing < rules.corner.yard_left_mm {
            out.push(format!("{wing} mm beside the corner {q:?} of {whole:?}"));
        }
        Poly::new(ring.clone())
    };
    let closed = q
        .arch
        .spaces
        .iter()
        .any(|s| s.kind == RoomKind::Terrace && s.level == q.levels[0].id);
    if ring.is_empty() && !closed {
        out.push("a rectangle without a terrace in its corner".into());
    }
    for l in &q.levels {
        let on = q.arch.spaces.iter().filter(|s| s.level == l.id);
        let have: i128 = on.map(|s| poly(&s.contour).area()).sum();
        if have != house.area() {
            out.push(format!("{} fills {have} of {} mm2", l.id, house.area()));
        }
    }

    // The roof.
    let r = &q.arch.roofs[0];
    let want = match k.roof {
        Some(RoofWishKind::Gable) => RoofKind::Gable,
        Some(RoofWishKind::Shed) => RoofKind::Shed,
        Some(RoofWishKind::Flat) => RoofKind::Flat,
        Some(RoofWishKind::Hip) => RoofKind::Hip,
        // Over a rectangle the usual roof, over an L a hip.
        _ if ring.is_empty() => RoofKind::Shed,
        _ => RoofKind::Hip,
    };
    if r.kind != want {
        out.push(format!("{:?} for {want:?}", r.kind));
    }
    let planes: Vec<Poly> = r
        .planes
        .iter()
        .map(|f| Poly::new(f.points.iter().map(|q| Pt::new(q.0 .0, q.1 .0)).collect()))
        .collect();
    let covered: i128 = planes
        .iter()
        .map(|f| sikkatu_geom::intersection(f, &house).unwrap().area())
        .sum();
    // The corners of the slopes are whole millimetres: slivers along their edges.
    if (covered - house.area()).abs() > 200_000 {
        out.push(format!("the roof covers {covered} of {} mm2", house.area()));
    }
    let plot = poly(&q.site.boundary.as_ref().unwrap().value);
    let beyond = |f: &Poly| sikkatu_geom::difference(f, &plot).unwrap().area() > 0;
    if planes.iter().any(beyond) {
        out.push("the roof goes beyond the plot".into());
    }

    // The doors to the outside.
    let clear = opening_rules().valley_clear_mm;
    let inner = ring
        .iter()
        .find(|q| x0 < q.x && q.x < x1 && y0 < q.y && q.y < y1);
    for o in q
        .arch
        .openings
        .iter()
        .filter(|o| o.kind == OpeningKind::Door)
    {
        let w = q.arch.walls.iter().find(|w| w.id == o.host).unwrap();
        let (Some(at), true) = (inner, w.external && w.level == q.levels[0].id) else {
            continue;
        };
        let line = wall_line(w).unwrap();
        let (across, along) = if line.along_x {
            (at.y, at.x)
        } else {
            (at.x, at.y)
        };
        if line.pos != across || along < line.lo || along > line.hi {
            continue;
        }
        let from = if line.a_low {
            line.lo + o.offset_mm.0
        } else {
            line.hi - o.offset_mm.0 - o.width_mm.0
        };
        let to = from + o.width_mm.0;
        // The rooms at the door: a hall may have no other wall, and a terrace on its other
        // side is under the roof.
        let beside: Vec<RoomKind> = q
            .arch
            .spaces
            .iter()
            .filter(|s| s.level == w.level)
            .filter(|s| {
                room_sides(&s.contour).iter().any(|t| {
                    (t.along_x, t.pos) == (line.along_x, line.pos) && t.lo < to && from < t.hi
                })
            })
            .map(|s| s.kind)
            .collect();
        let hall = matches!(beside[..], [RoomKind::Hall | RoomKind::Corridor]);
        let near = (from - along).max(along - to);
        if near < clear && beside.len() == 1 && !hall {
            let id = &o.id;
            out.push(format!(
                "{id}, a door of {beside:?}, {near} mm from the valley at {at:?}"
            ));
        }
    }

    // What the user asked for and what he is told.
    for w in wishes(q) {
        let shape = w.requirement == "shape";
        if shape && w.status != WishStatus::Met {
            out.push(format!("{}: {:?}", w.requirement, w.detail));
        }
    }
    let texts = sikkatu_verify::plan::plan_texts();
    let told = |t: &str| c.explain.contains(t.split('{').next().unwrap());
    if !(told(&texts.corner.yard) || told(&texts.corner.covered)) || !told(&texts.pipes.far) {
        out.push(c.explain.clone());
    }
    if c.explain.contains('{') {
        out.push(format!("a hole in {}", c.explain));
    }
    out
}

#[test]
fn l_shape() {
    let cases: u32 = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1000);
    let config = Config {
        cases,
        failure_persistence: None,
        max_shrink_iters: 60,
        ..Config::default()
    };
    let rng = TestRng::deterministic_rng(RngAlgorithm::ChaCha);
    let mut runner = TestRunner::new_with_rng(config, rng);
    let (tried, given) = (Cell::new(0u32), Cell::new(0u32));
    let opts = Options {
        budget: Some(20_000),
        beam: Some(12),
        footprints: Some(2),
        ways: false,
        ..Options::default()
    };
    runner
        .run(&case(), |c| {
            let p = project(&c);
            let _lang = sikkatu_model::lang::Scope::enter(sikkatu_model::lang::of_project(&p));
            let fine = input_issues(&p);
            prop_assume!(fine.iter().all(|i| i.severity != Severity::Error));
            tried.set(tried.get() + 1);
            match generate(&p, &opts) {
                Ok(g) => {
                    given.set(given.get() + 1);
                    for v in &g.candidates {
                        let bad = faults(&c, &applied(&p, v), v);
                        prop_assert!(bad.is_empty(), "{c:?} {}: {bad:#?}", v.id);
                    }
                }
                Err(Failure::NoCandidate(n)) => {
                    prop_assert!(n.issue.code.as_str() == "plan-no-candidate");
                }
                Err(Failure::Zoning(z)) => prop_assert!(false, "{z:?}"),
            }
            Ok(())
        })
        .unwrap();
    let (tried, given) = (tried.get(), given.get());
    eprintln!("{given} of {tried} briefs gave an L");
    assert!(2 * given >= tried, "{given} of {tried} briefs gave an L");
}
