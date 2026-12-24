// SPDX-License-Identifier: AGPL-3.0-or-later
//! Properties of the generator on random briefs (`proptest`, 250 cases; the number of
//! cases can be set by `PROPTEST_CASES`). A brief is a rectangular plot with setbacks, an
//! entrance, a north, one or two storeys and two to eight rooms of the kinds of
//! `data/room_kinds.json`, sometimes with the area of the house; one the check `input`
//! refuses is skipped. For every brief:
//!
//! - nothing panics;
//! - every variant passes the check `plan` without an error (overlaps, gaps, setbacks, areas,
//!   widths, the grid, one outline, the program, spans);
//! - no room is a tunnel, a bathroom least of all (`tunnel` of `data/plan_rules.json`, PR
//!   3.16);
//! - on every storey the net areas of the rooms add up to the outline less the walls
//!   inside it, within 1 mm² per room;
//! - at least three briefs of four give a variant (a generator that gives up on
//!   everything would pass the rest; on x86_64 90 % do);
//! - when the seed asked for gives none, the next seeds try (`seeds_more`, PR 3.15): some
//!   briefs get their variants so, and each of those variants says which seed it is from.
//!
//! The cases come from a fixed seed, so a failure repeats; the searches are small
//! (`budget` 20 000, beam 12, three outlines) to keep the cases quick.
//! `PROPS_BUDGET` sets another budget and `PROPS_STATS` prints the briefs that gave no
//! variant, for tuning.

use std::cell::Cell;

use proptest::prelude::*;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use sikkatu_geom::ortho::{or, Raster, Rect};
use sikkatu_geom::Poly;
use sikkatu_model::input::input_issues;
use sikkatu_model::program::{kind_data, plan_rules};
use sikkatu_model::units::{Deg, Mm, Real};
use sikkatu_model::{
    AreaRange, Fact, ProgramLevel, ProgramRoom, Project, RoomKind, Severity, Side, Source, SpcId,
    Timestamp, Title, Uuid, Xy,
};
use sikkatu_plan::{generate, Candidate, Failure, Options};
use sikkatu_verify::plan::net_dims;
use sikkatu_verify::plan_issues;

const KINDS: [RoomKind; 11] = [
    RoomKind::Living,
    RoomKind::Bedroom,
    RoomKind::Bedroom,
    RoomKind::Kitchen,
    RoomKind::Bathroom,
    RoomKind::Office,
    RoomKind::Dining,
    RoomKind::Storage,
    RoomKind::Toilet,
    RoomKind::Terrace,
    RoomKind::Carport,
];

#[derive(Clone, Debug)]
struct Case {
    levels: u8,
    plot: (i64, i64),
    setback: i64,
    entry: u8,
    north: f64,
    rooms: Vec<(usize, f64, u8)>,
    total: Option<f64>,
}

fn case() -> impl Strategy<Value = Case> {
    (
        1u8..=2,
        (120i64..=300, 150i64..=400),
        10i64..=30,
        0u8..4,
        0u32..24,
        prop::collection::vec((2usize..KINDS.len(), 80u32..=120, 0u8..6), 0..=6),
        prop::option::of(100u32..=140),
    )
        .prop_map(|(levels, (w, d), sb, entry, north, extra, total)| {
            // A living room and a bedroom always: the brief must have its bedrooms.
            let mut rooms = vec![(0usize, 1.0, 0u8), (1usize, 1.0, 0u8)];
            rooms.extend(
                extra
                    .into_iter()
                    .map(|(k, f, l)| (k, f64::from(f) / 100.0, l)),
            );
            Case {
                levels,
                plot: (w * 100, d * 100),
                setback: sb * 100,
                entry,
                north: f64::from(north) * 15.0,
                rooms,
                total: total.map(|t| f64::from(t) / 100.0),
            }
        })
}

fn user() -> Source {
    Source::User {
        op: std::num::NonZeroU64::new(1).unwrap(),
        quote: "x".into(),
    }
}

fn project(c: &Case) -> Project {
    let mut p = Project::new(
        Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        Title::parse("props").unwrap(),
        Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
    );
    let (w, d) = c.plot;
    p.site.boundary = Some(Fact::new(
        vec![Xy::new(0, 0), Xy::new(w, 0), Xy::new(w, d), Xy::new(0, d)],
        user(),
    ));
    p.site.setbacks = Some(Fact::new(vec![Mm(c.setback); 4], user()));
    p.site.north_angle_deg = Some(Fact::new(Deg(c.north), user()));
    p.brief.levels_count = Some(Fact::new(c.levels, user()));
    let side = [Side::N, Side::E, Side::S, Side::W][usize::from(c.entry)];
    p.brief.entry_side = Some(Fact::new(side, user()));
    let mut sum = 0.0;
    for (n, &(k, f, l)) in c.rooms.iter().enumerate() {
        let kind = KINDS[k];
        let a = kind_data(kind).area_m2;
        let target = (a.target * f).max(a.min).min(a.max);
        sum += target;
        // The living room and the bedroom go where the rules put them; another room
        // sometimes has its storey named (`l` 0 or 1 of 0..5).
        let level = if n >= 2 && c.levels > 1 && l < c.levels {
            ProgramLevel::Index(l)
        } else {
            ProgramLevel::Any(sikkatu_model::AnyLevel::Any)
        };
        p.brief.program.push(ProgramRoom {
            id: SpcId::new(n as u64 + 1),
            kind,
            name: format!("Room {}", n + 1),
            level,
            area_m2: Fact::new(
                AreaRange {
                    min: Real(a.min),
                    target: Real(target),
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
    p.brief.total_area_m2 = Some(Fact::new(Real(c.total.unwrap_or(1.1) * sum * 1.1), user()));
    p.meta
        .next_id
        .insert("spc".into(), c.rooms.len() as u64 + 1);
    p
}

/// The project a variant makes of `p`.
fn applied(p: &Project, c: &Candidate) -> Project {
    let mut q = p.clone();
    q.levels = c.levels.clone();
    q.grid = c.grid.clone();
    q.lib.materials.extend(c.lib.materials.iter().cloned());
    q.lib.wall_types.extend(c.lib.wall_types.iter().cloned());
    q.lib
        .opening_types
        .extend(c.lib.opening_types.iter().cloned());
    q.arch = c.arch.clone();
    // Counters above every number in use, as plan.apply leaves them.
    let ids: Vec<&str> = q
        .levels
        .iter()
        .map(|x| x.id.as_str())
        .chain(q.grid.iter().map(|x| x.id.as_str()))
        .chain(q.lib.materials.iter().map(|x| x.id.as_str()))
        .chain(q.lib.wall_types.iter().map(|x| x.id.as_str()))
        .chain(q.lib.opening_types.iter().map(|x| x.id.as_str()))
        .chain(q.arch.spaces.iter().map(|x| x.id.as_str()))
        .chain(q.arch.walls.iter().map(|x| x.id.as_str()))
        .chain(q.arch.openings.iter().map(|x| x.id.as_str()))
        .chain(q.arch.stairs.iter().map(|x| x.id.as_str()))
        .chain(q.arch.roofs.iter().map(|x| x.id.as_str()))
        .collect();
    let mut next = q.meta.next_id.clone();
    for id in ids {
        if let Some((prefix, n)) = sikkatu_model::split_id(id) {
            let e = next.entry(prefix.to_string()).or_insert(1);
            *e = (*e).max(n + 1);
        }
    }
    q.meta.next_id = next;
    q.normalize();
    q
}

/// On every storey: the outline less the walls inside it, and the sum of the net areas
/// of its rooms, mm², and the number of rooms.
fn balances(q: &Project, c: &Candidate) -> Vec<(i128, i128, usize)> {
    let [x0, y0, x1, y1] = c.footprint;
    let fp = Rect::new(x0, y0, x1, y1).poly();
    let thick = |w: &sikkatu_model::Wall| {
        q.lib
            .wall_types
            .iter()
            .find(|t| t.id == w.wall_type)
            .map(|t| t.thickness_mm.0)
            .unwrap()
    };
    let mut out = Vec::new();
    for l in &q.levels {
        let strips: Vec<Poly> = q
            .arch
            .walls
            .iter()
            .filter(|w| w.level == l.id)
            .map(|w| {
                let h = thick(w) / 2;
                let (a, b) = (w.a, w.b);
                let (lx, hx) = (a.0 .0.min(b.0 .0), a.0 .0.max(b.0 .0));
                let (ly, hy) = (a.1 .0.min(b.1 .0), a.1 .0.max(b.1 .0));
                if ly == hy {
                    Rect::new(lx, ly - h, hx, ly + h).poly()
                } else {
                    Rect::new(lx - h, ly, lx + h, hy).poly()
                }
            })
            .collect();
        let mut refs: Vec<&Poly> = strips.iter().collect();
        refs.push(&fp);
        let ras = Raster::new(&refs, &[]);
        let mut walls = ras.empty();
        for s in &strips {
            walls = or(&walls, &ras.mask(s));
        }
        let fp_mask = ras.mask(&fp);
        let inside: Vec<bool> = walls.iter().zip(&fp_mask).map(|(&a, &b)| a && b).collect();
        let free = ras.area(&fp_mask) - ras.area(&inside);
        let rooms: Vec<&sikkatu_model::Space> =
            q.arch.spaces.iter().filter(|s| s.level == l.id).collect();
        let net: i128 = rooms
            .iter()
            .map(|s| (s.net_area_m2.0 * 1e6).round() as i128)
            .sum();
        out.push((free, net, rooms.len()));
    }
    out
}

#[test]
fn random_briefs() {
    let cases: u32 = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(250);
    let config = Config {
        cases,
        failure_persistence: None,
        ..Config::default()
    };
    let mut runner =
        TestRunner::new_with_rng(config, TestRng::deterministic_rng(RngAlgorithm::ChaCha));
    let tried = Cell::new(0u32);
    let given = Cell::new(0u32);
    let other_seed = Cell::new(0u32);
    let opts = Options {
        budget: Some(
            std::env::var("PROPS_BUDGET")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(20_000),
        ),
        beam: Some(12),
        footprints: Some(3),
        ways: false,
        ..Options::default()
    };
    runner
        .run(&case(), |c| {
            let p = project(&c);
            // The variants are in the language of the brief (PR 3.16).
            let _lang = sikkatu_model::lang::Scope::enter(sikkatu_model::lang::of_project(&p));
            prop_assume!(input_issues(&p)
                .iter()
                .all(|i| i.severity != Severity::Error));
            tried.set(tried.get() + 1);
            match generate(&p, &opts) {
                Ok(g) => {
                    given.set(given.get() + 1);
                    // From another seed than the one asked: every variant says so.
                    if g.seed != opts.seed {
                        other_seed.set(other_seed.get() + 1);
                        let note = sikkatu_verify::plan::plan_texts()
                            .other_seed
                            .replace("{asked}", &opts.seed.to_string())
                            .replace("{seed}", &g.seed.to_string());
                        for cand in &g.candidates {
                            prop_assert!(cand.explain.ends_with(&note), "{c:?}");
                        }
                    }
                    for cand in &g.candidates {
                        let q = applied(&p, cand);
                        let (issues, _) = plan_issues(&q);
                        // The plan, and the checks of the model it makes.
                        let errors: Vec<_> = issues
                            .iter()
                            .chain(&sikkatu_model::validate(&q))
                            .filter(|i| i.severity == Severity::Error)
                            // plan.apply stamps the origins; this test does not.
                            .filter(|i| i.code.as_str() != "origin-missing")
                            .map(|i| i.message.clone())
                            .collect();
                        prop_assert!(errors.is_empty(), "{c:?}: {errors:?}");
                        for s in &q.arch.spaces {
                            let (w, d) = net_dims(&q, s).unwrap();
                            let open = plan_rules().is_open(s.kind);
                            prop_assert!(
                                open || !plan_rules().tunnel.is(s.kind, w, d),
                                "{c:?}: {} {w} x {d}",
                                s.id
                            );
                        }
                        for (free, net, n) in balances(&q, cand) {
                            prop_assert!(
                                (free - net).abs() <= n as i128,
                                "{c:?}: outline less walls {free}, rooms {net}"
                            );
                        }
                    }
                }
                Err(Failure::NoCandidate(n)) => {
                    if std::env::var("PROPS_STATS").is_ok() {
                        eprintln!(
                            "FAIL levels {} rooms {:?} tried {} {:?}",
                            c.levels,
                            c.rooms
                                .iter()
                                .map(|r| format!("{:?}{}", KINDS[r.0], r.2))
                                .collect::<Vec<_>>(),
                            n.tried,
                            n.violations
                        );
                    }
                    prop_assert!(n.issue.code.as_str() == "plan-no-candidate");
                }
                Err(Failure::Zoning(z)) => prop_assert!(false, "{z:?}"),
            }
            Ok(())
        })
        .unwrap();
    eprintln!(
        "{} of {} briefs gave a variant, {} of them from another seed",
        given.get(),
        tried.get(),
        other_seed.get()
    );
    assert!(other_seed.get() > 0, "no brief needed another seed");
    assert!(
        given.get() * 4 >= tried.get() * 3,
        "{} of {} briefs gave a variant",
        given.get(),
        tried.get()
    );
}
