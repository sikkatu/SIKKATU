// SPDX-License-Identifier: AGPL-3.0-or-later
//! Properties of a U-shaped house of two storeys on random briefs that ask for one (PR 5.7;
//! `proptest`, 100 briefs, `PROPTEST_CASES` sets another number). A brief has a rectangular plot,
//! an entrance, a north, a winter or none, a kitchen, a living room, three bedrooms, two bathrooms
//! and up to six more rooms, a wish for the yard, for the roof and for the paving of the terraces
//! in some. For every variant:
//!
//! - the checks `plan` and those of the model find no error;
//! - the outline is a box with a yard in the middle of a side of it, two corners turned inwards;
//!   the upper storey has the two roofs of the wings for terraces and nothing else open;
//! - every terrace has a door from the house, a parapet of 1.2 m over its paving on each open side,
//!   two gullies where there is a winter and a spout where there is none, and an overflow, none of
//!   them over a door or a window; its falls rise no more than 2 % of the way to a drain;
//! - the rooms under it are 2.5 m high at the least;
//! - the roof, a hip where the brief asks for none, covers the bar and no more of a terrace than its
//!   eaves do, never the middle of one;
//! - no riser of the lower storey stands under a terrace;
//! - the wishes for the shape are met, and the user is told of the yard and of the terraces.
//!
//! At least half of the briefs give a house with the small searches of the test.

use std::cell::Cell;
use std::num::NonZeroU64;

use proptest::prelude::*;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use sikkatu_geom::ortho::Rect;
use sikkatu_geom::{Location, Poly, Pt};
use sikkatu_model::input::input_issues;
use sikkatu_model::program::{kind_data, plan_rules};
use sikkatu_model::terrace::{self, terrace_rules};
use sikkatu_model::units::{poly, Deg, Mm, Real};
use sikkatu_model::{
    AnyLevel, AreaRange, DrainKind, Fact, Footprint, FootprintShape, OpeningKind, Paving,
    ProgramLevel, ProgramRoom, Project, RoofKind, RoofWish, RoofWishKind, RoomKind, Severity, Side,
    Snow, Source, Space, SpcId, Timestamp, Title, Uuid, Xy, YardWish,
};
use sikkatu_plan::{generate, wings, Candidate, Failure, Options};
use sikkatu_verify::brief::{wishes, WishStatus};
use sikkatu_verify::layout::{room_at, room_sides, uncovered, wall_line};
use sikkatu_verify::plan_issues;

mod common;
use common::applied;

const MORE: [RoomKind; 8] = [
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
    plot: (i64, i64),
    setback: i64,
    entry: u8,
    north: f64,
    more: Vec<usize>,
    /// The area the brief names, as a share of what its rooms want.
    size: f64,
    /// The areas of its rooms are the user's.
    named: bool,
    winter: bool,
    yard: Option<YardWish>,
    roof: Option<RoofWishKind>,
    paving: Option<Paving>,
}

fn case() -> impl Strategy<Value = Case> {
    let yard = prop_oneof![
        2 => Just(None),
        1 => Just(Some(YardWish::Sun)),
        1 => Just(Some(YardWish::Shade)),
        1 => Just(Some(YardWish::Away)),
    ];
    let roof = prop_oneof![
        3 => Just(None),
        1 => Just(Some(RoofWishKind::Hip)),
        1 => Just(Some(RoofWishKind::Gable)),
        1 => Just(Some(RoofWishKind::Shed)),
        1 => Just(Some(RoofWishKind::Flat)),
    ];
    let paving = prop::option::of(prop::sample::select(Paving::ALL.to_vec()));
    (
        (240i64..=360, 240i64..=420),
        10i64..=30,
        0u8..4,
        0u32..24,
        prop::collection::vec(0usize..MORE.len(), 0..=6),
        (90u32..=130, any::<bool>()),
        any::<bool>(),
        (yard, roof, paving),
    )
        .prop_map(
            |((w, d), sb, entry, north, more, (size, named), winter, (yard, roof, paving))| Case {
                plot: (w * 100, d * 100),
                setback: sb * 100,
                entry,
                north: f64::from(north) * 15.0,
                more,
                size: f64::from(size) / 100.0,
                named,
                winter,
                yard,
                roof,
                paving,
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
        Title::parse("u").unwrap(),
        Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
    );
    let (w, d) = c.plot;
    let land = [(0, 0), (w, 0), (w, d), (0, d)];
    let land = land.into_iter().map(|(x, y)| Xy::new(x, y)).collect();
    p.site.boundary = Some(Fact::new(land, user()));
    p.site.setbacks = Some(Fact::new(vec![Mm(c.setback); 4], user()));
    p.site.north_angle_deg = Some(Fact::new(Deg(c.north), user()));
    let snow = Snow {
        ground_kpa: Real(if c.winter { 1.5 } else { 0.0 }),
        region: None,
    };
    p.site.snow = Some(Fact::new(snow, user()));
    p.brief.levels_count = Some(Fact::new(2, user()));
    let side = [Side::N, Side::E, Side::S, Side::W][usize::from(c.entry)];
    p.brief.entry_side = Some(Fact::new(side, user()));
    let always = [
        RoomKind::Living,
        RoomKind::Kitchen,
        RoomKind::Bedroom,
        RoomKind::Bedroom,
        RoomKind::Bedroom,
        RoomKind::Bathroom,
        RoomKind::Bathroom,
    ];
    let kinds = always.into_iter().chain(c.more.iter().map(|&k| MORE[k]));
    let mut sum = 0.0;
    // Areas the user named stay, the usual ones may grow with the house.
    let area = match c.named {
        true => user(),
        false => Source::Default {
            rule: "brief.areas".into(),
        },
    };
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
                area.clone(),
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
    // With the halls and the stair, and no less than a U takes.
    let total = (sum * 1.35 * c.size).max(plan_rules().wings_from_m2);
    p.brief.total_area_m2 = Some(Fact::new(Real(total), user()));
    p.brief.footprint = Some(Fact::new(
        Footprint {
            max_area_m2: None,
            max_side_mm: None,
            shape: FootprintShape::U,
            yard: c.yard,
        },
        user(),
    ));
    if c.roof.is_some() || c.paving.is_some() {
        let mut wish = RoofWish::of(c.roof.unwrap_or(RoofWishKind::Any));
        wish.paving = c.paving;
        p.brief.roof = Some(Fact::new(wish, user()));
    }
    let next = p.brief.program.len() as u64 + 1;
    p.meta.next_id.insert("spc".into(), next);
    p
}

/// What is wrong with the terrace `s` of the plan `q`.
fn terrace_faults(k: &Case, q: &Project, s: &Space) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let r = terrace_rules();
    let sky = s.open_sky.as_ref().unwrap();
    let contour = poly(&s.contour).to_ccw();
    let mut fault = |what: String| out.push(format!("{}: {what}", s.id));
    if sky.paving != k.paving.unwrap_or(Paving::Pedestals) {
        fault(format!("paved with {:?}", sky.paving));
    }
    if (sky.insulation_mm.0 > 0) != k.winter {
        fault(format!("{} mm of insulation", sky.insulation_mm.0));
    }
    // A door from the house.
    let all: Vec<&Space> = q.arch.spaces.iter().collect();
    let on: Vec<usize> = (0..all.len())
        .filter(|i| all[*i].level == s.level)
        .collect();
    let doors = q.arch.openings.iter().filter(|o| {
        let w = q.arch.walls.iter().find(|w| w.id == o.host).unwrap();
        let (Some(l), true) = (wall_line(w), o.kind == OpeningKind::Door) else {
            return false;
        };
        let (lo, hi) = l.span_of(o);
        let at = |high| room_at(&all, &on, l.along_x, l.pos, lo, hi, high).map(|i| all[i]);
        let sides = [at(false), at(true)];
        let mine = sides.iter().flatten().any(|x| x.id == s.id);
        w.level == s.level && mine && sides.iter().flatten().any(|x| x.open_sky.is_none())
    });
    if doors.count() == 0 {
        fault("no door".into());
    }
    // A parapet where nothing is beside it.
    let parapets: Vec<_> = (q.arch.walls.iter())
        .filter(|w| terrace::parapet_of(q, w).is_some_and(|o| o.id == s.id))
        .collect();
    for w in &parapets {
        let t = q
            .lib
            .wall_types
            .iter()
            .find(|t| t.id == w.wall_type)
            .unwrap();
        // Its paving is 50 mm under the sill, the floor of the rooms 62 mm over the slab.
        if w.height_mm.0 < 1200 + 62 - 50 || !w.bends.is_empty() || t.thickness_mm.0 < 120 {
            let (high, thick) = (w.height_mm.0, t.thickness_mm.0);
            fault(format!("a parapet {high} high, {thick} thick"));
        }
    }
    for sd in room_sides(&s.contour) {
        let others = q
            .arch
            .spaces
            .iter()
            .filter(|o| o.level == s.level && o.id != s.id);
        let beside: Vec<(i64, i64)> = others
            .flat_map(|o| room_sides(&o.contour))
            .filter(|o| (o.along_x, o.pos) == (sd.along_x, sd.pos))
            .map(|o| (o.lo, o.hi))
            .collect();
        for (lo, hi) in uncovered(sd.lo, sd.hi, &beside) {
            let lines = parapets.iter().filter_map(|w| wall_line(w));
            let lines = lines.filter(|l| (l.along_x, l.pos) == (sd.along_x, sd.pos));
            let have: Vec<(i64, i64)> = lines.map(|l| (l.lo, l.hi)).collect();
            if !uncovered(lo, hi, &have).is_empty() {
                fault(format!("open at {} from {lo} to {hi}", sd.pos));
            }
        }
    }
    // The water: by hand, 2 % up from the nearest drain along the longer of the two ways to it.
    let of = |kinds: &[DrainKind]| -> Vec<(i64, i64)> {
        let all = sky.drains.iter().filter(|d| kinds.contains(&d.kind));
        all.map(|d| (d.at.0 .0, d.at.1 .0)).collect()
    };
    let down = match k.winter {
        true => of(&[DrainKind::Gully]),
        false => of(&[DrainKind::Spout]),
    };
    let want = ((contour.area() as f64 / 5e7).ceil() as usize).max(1 + usize::from(k.winter));
    if down.len() < want || down.len() != sky.drains.len() - of(&[DrainKind::Overflow]).len() {
        fault(format!(
            "{} drains for {want}: {:?}",
            down.len(),
            sky.drains
        ));
    }
    if of(&[DrainKind::Overflow]).len() != 1 {
        fault("no overflow".into());
    }
    let far = contour.points().iter().map(|c| {
        let of = |d: &(i64, i64)| (c.x - d.0).abs().max((c.y - d.1).abs());
        down.iter().map(of).min().unwrap_or(0)
    });
    let rise = far.max().unwrap_or(0) as f64 * 0.02;
    let laid = terrace::buildup(s, sky);
    let falls = laid.layers.iter().find(|l| l.key == "falls").unwrap();
    if ((falls.mm[1] - falls.mm[0]) as f64 - rise).abs() > 1.5 {
        fault(format!("falls of {:?} mm, by hand {rise}", falls.mm));
    }
    let below = q.levels.iter().min_by_key(|l| l.elevation_mm).unwrap();
    for (x, y) in of(&[DrainKind::Spout, DrainKind::Overflow]) {
        let over = q.arch.openings.iter().any(|o| {
            let w = q.arch.walls.iter().find(|w| w.id == o.host).unwrap();
            let l = wall_line(w).unwrap();
            let (t, across) = if l.along_x { (x, y) } else { (y, x) };
            let (lo, hi) = l.span_of(o);
            w.level == below.id && across == l.pos && lo < t && t < hi
        });
        if over {
            fault(format!("water over an opening at ({x}, {y})"));
        }
    }
    for (x, y) in of(&[DrainKind::Gully]) {
        // From the inner face of the parapet, which is 20 mm inside its line.
        let clear = parapets.iter().filter_map(|w| wall_line(w)).all(|l| {
            let across = if l.along_x { y } else { x };
            (across - l.pos).abs() >= r.drains.from_parapet_mm + 20
        });
        if contour.locate(Pt::new(x, y)) != Location::Inside || !clear {
            fault(format!("a gully at ({x}, {y})"));
        }
    }
    // The rooms under it: the storey less the lower slab, 200 mm of it, and the floor.
    let room = below.height_mm.0 - terrace::drop_mm(s, sky) - 200 - 62;
    if room < 2500 {
        fault(format!("{room} mm under it"));
    }
    // The eaves.
    let planes = q.arch.roofs.iter().flat_map(|r| r.planes.iter());
    let xs = contour.points().iter().map(|c| c.x);
    let ys = contour.points().iter().map(|c| c.y);
    let middle = Pt::new(
        (xs.clone().min().unwrap() + xs.max().unwrap()) / 2,
        (ys.clone().min().unwrap() + ys.max().unwrap()) / 2,
    );
    for f in planes {
        let f = Poly::new(f.points.iter().map(|c| Pt::new(c.0 .0, c.1 .0)).collect());
        if f.locate(middle) != Location::Outside {
            fault("the roof is over the middle of it".into());
        }
    }
    out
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

    // The outline: eight corners round the yard.
    let [x0, y0, x1, y1] = c.footprint;
    let whole = Rect::new(x0, y0, x1, y1);
    let ring: Vec<Pt> = c.outline.iter().map(|q| Pt::new(q[0], q[1])).collect();
    let on = |q: &&Pt| q.x == x0 || q.x == x1 || q.y == y0 || q.y == y1;
    let inner: Vec<&Pt> = ring.iter().filter(|q| !on(q)).collect();
    let [a, b] = inner[..] else {
        out.push(format!("an outline {ring:?} in {whole:?}"));
        return out;
    };
    let house = Poly::new(ring.clone());
    // The yard: what the box has and the outline has not.
    let yard = sikkatu_geom::difference(&whole.poly(), &house).unwrap();
    let yard = &yard.shapes[0].outer;
    let of = |f: fn(&Pt) -> i64| {
        let all = || yard.points().iter().map(f);
        (all().min().unwrap(), all().max().unwrap())
    };
    let ((nx0, nx1), (ny0, ny1)) = (of(|q| q.x), of(|q| q.y));
    let notch = Rect::new(nx0, ny0, nx1, ny1);
    let Some((bar, [one, two])) = wings::parts_of(&whole, &notch) else {
        out.push(format!("a yard {notch:?} of {a:?} {b:?} in {whole:?}"));
        return out;
    };
    let rules = &sikkatu_plan::weights::base().wings;
    for w in [one, two] {
        let along = if bar.width() == whole.width() {
            w.width()
        } else {
            w.height()
        };
        if along < rules.wing_mm[0] {
            out.push(format!("a wing {w:?}"));
        }
    }
    let upper = q.levels.iter().max_by_key(|l| l.elevation_mm).unwrap();
    for l in &q.levels {
        let on = q.arch.spaces.iter().filter(|s| s.level == l.id);
        let have: i128 = on.map(|s| poly(&s.contour).area()).sum();
        if have != house.area() {
            out.push(format!("{} fills {have} of {} mm2", l.id, house.area()));
        }
    }
    let sky: Vec<&Space> = q
        .arch
        .spaces
        .iter()
        .filter(|s| s.open_sky.is_some())
        .collect();
    let mut roofs: Vec<i128> = sky.iter().map(|s| poly(&s.contour).area()).collect();
    let mut want = vec![one.area(), two.area()];
    roofs.sort_unstable();
    want.sort_unstable();
    if roofs != want || sky.iter().any(|s| s.level != upper.id) {
        out.push(format!("terraces of {roofs:?} mm2 for {want:?}"));
    }
    for s in &sky {
        out.extend(terrace_faults(k, q, s));
    }

    // The roof over the bar.
    let r = &q.arch.roofs[0];
    let want = match k.roof {
        Some(RoofWishKind::Gable) => RoofKind::Gable,
        Some(RoofWishKind::Shed) => RoofKind::Shed,
        Some(RoofWishKind::Flat) => RoofKind::Flat,
        _ => RoofKind::Hip,
    };
    if r.kind != want {
        out.push(format!("{:?} for {want:?}", r.kind));
    }
    let planes = r.planes.iter().map(|f| {
        let points = f.points.iter().map(|q| Pt::new(q.0 .0, q.1 .0));
        Poly::new(points.collect())
    });
    let covered: i128 = planes
        .map(|f| sikkatu_geom::intersection(&f, &bar.poly()).unwrap().area())
        .sum();
    if (covered - bar.area()).abs() > 200_000 {
        out.push(format!("the roof covers {covered} of {} mm2", bar.area()));
    }

    // The risers of the lower storey go up in the bar.
    for p in &c.risers[0] {
        let [x, y] = *p;
        if x < bar.x0 || x > bar.x1 || y < bar.y0 || y > bar.y1 {
            out.push(format!("a riser at ({x}, {y}) under a terrace"));
        }
    }

    // What the user asked for and what he is told.
    for w in wishes(q) {
        if w.requirement == "shape" && w.status != WishStatus::Met {
            out.push(format!("{}: {:?}", w.requirement, w.detail));
        }
    }
    let texts = sikkatu_verify::plan::plan_texts();
    let told = |t: &str| c.explain.contains(t.split('{').next().unwrap());
    if !told(&texts.wings.yard) || !told(&texts.wings.terraces) || c.explain.contains('{') {
        out.push(c.explain.clone());
    }
    out
}

#[test]
fn u_shape() {
    let cases: u32 = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100);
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
        budget: Some(40_000),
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
    eprintln!("{given} of {tried} briefs gave a U");
    assert!(2 * given >= tried, "{given} of {tried} briefs gave a U");
}
