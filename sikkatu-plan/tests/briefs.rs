// SPDX-License-Identifier: AGPL-3.0-or-later
//! The generator on the briefs of `tests/briefs/` (their `site` and `brief` as reading
//! gave them) and on briefs no plan can serve.
//!
//! - b01-b03, b09-b12 give variants; each one passes the check `plan` without an error,
//!   every room of the program is on its storey, the stair stands in one place, and the
//!   roof is the one the brief asks for, with the slope it names: a gable in b01 and b09, a
//!   hip of 30 degrees in b11, in b12 one of 35 and along its edges of 20 degrees that goes
//!   0.4 m beyond the walls and is no higher than 7 m (PR 5.7).
//! - The same seed gives the same bytes; the bytes of b01 with seed 1 are the ones of
//!   x86_64, and the tablet (aarch64) gives them too.
//! - b07 and three briefs made here give `plan-no-candidate` and no geometry: rooms too
//!   big for the plot, a plot too narrow for the living room, a bathroom that must
//!   touch four bedrooms (no layout at all since PR 3.15).
//! - A zoning of an agent moves a room; one that names a room the brief does not have
//!   is refused.
//! - Since PR 3.15: the variants of a brief differ (an outline of another size, or rooms
//!   that hold a fifth of the floor moved, and since PR 3.19 however the house is turned); two bedrooms of one size in b01 come out alike; rooms
//!   the brief binds share a storey, and bound rooms on two storeys are refused before
//!   any search; a house its rooms cannot fill says why in its explanation.

use serde_json::Value;
use sikkatu_model::units::Real;
use sikkatu_model::{
    sha256_hex, Adjacency, AdjacencyRule, Brief, Fact, Footprint, FootprintShape, OpeningKind,
    Operation, Project, RoofKind, RoofWishKind, RoomKind, Severity, Site, Source, Timestamp, Title,
    Uuid, Xy,
};
use sikkatu_plan::zoning::{ZoneRoom, Zoning};
use sikkatu_plan::{candidates_json, generate, Candidate, Failure, Options};
use sikkatu_verify::plan_issues;

fn project(name: &str) -> Project {
    let text = std::fs::read_to_string(format!(
        "{}/../tests/briefs/{name}.brief.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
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
    q.normalize();
    q
}

/// The share of the floor of `a` in rooms that stand more than 1.5 m from a room of their
/// storey and kind in `b`, whichever way `b` is turned over or round; the places are
/// compared within the outlines, each room of `b` stands for one of `a`.
fn moved_share(a: &Candidate, b: &Candidate) -> f64 {
    use std::collections::BTreeMap;
    type Rooms = BTreeMap<(String, String), Vec<(f64, f64, f64)>>;
    let rooms = |c: &Candidate| {
        let [x0, y0, x1, y1] = c.footprint.map(|v| v as f64);
        let mut m: Rooms = BTreeMap::new();
        for s in &c.arch.spaces {
            let mid = |v: Vec<i64>| (v.iter().min().unwrap() + v.iter().max().unwrap()) as f64;
            let x = mid(s.contour.iter().map(|v| v.0 .0).collect()) / 2.0;
            let y = mid(s.contour.iter().map(|v| v.1 .0).collect()) / 2.0;
            m.entry((s.level.to_string(), format!("{:?}", s.kind)))
                .or_default()
                .push(((x - x0) / (x1 - x0), (y - y0) / (y1 - y0), s.net_area_m2.0));
        }
        m
    };
    let (ra, rb) = (rooms(a), rooms(b));
    let [x0, y0, x1, y1] = b.footprint.map(|v| v as f64);
    let total: f64 = ra.values().flatten().map(|r| r.2).sum();
    let way = |k: usize| -> f64 {
        let turn = |x: f64, y: f64| {
            let (x, y) = if k & 4 > 0 { (y, x) } else { (x, y) };
            (
                if k & 1 > 0 { 1.0 - x } else { x },
                if k & 2 > 0 { 1.0 - y } else { y },
            )
        };
        let mut moved = 0.0;
        for (key, pts) in &ra {
            let mut free = rb.get(key).cloned().unwrap_or_default();
            for p in pts {
                let (x, y) = turn(p.0, p.1);
                let far = |q: &(f64, f64, f64)| {
                    let (dx, dy) = ((q.0 - x) * (x1 - x0), (q.1 - y) * (y1 - y0));
                    dx * dx + dy * dy
                };
                let near = (0..free.len()).min_by(|&i, &j| far(&free[i]).total_cmp(&far(&free[j])));
                match near {
                    Some(i) if far(&free[i]) <= 1500.0 * 1500.0 => {
                        free.swap_remove(i);
                    }
                    _ => moved += p.2,
                }
            }
        }
        moved / total
    };
    (0..8).map(way).fold(1.0, f64::min)
}

/// Whether `a` and `b` are one house turned or moved over the plot: the sides nearly as long,
/// the rooms in the same places (PR 3.19).
fn same_house(a: &Candidate, b: &Candidate) -> bool {
    let sides = |c: &Candidate| {
        let [x0, y0, x1, y1] = c.footprint;
        let (w, d) = ((x1 - x0) as f64, (y1 - y0) as f64);
        (w.max(d), w.min(d))
    };
    let near = |x: f64, y: f64| (x - y).abs() <= 0.1 * x.max(y);
    let ((la, sa), (lb, sb)) = (sides(a), sides(b));
    near(la, lb) && near(sa, sb) && moved_share(a, b).min(moved_share(b, a)) < 0.199
}

fn no_candidate(p: &Project) -> sikkatu_plan::NoCandidate {
    // What cannot be cut cannot be cut by a short search either.
    let o = Options {
        budget: Some(200_000),
        ways: false,
        ..Options::default()
    };
    match generate(p, &o) {
        Err(Failure::NoCandidate(n)) => *n,
        Err(e) => panic!("{e:?}"),
        Ok(g) => panic!("{} variants", g.candidates.len()),
    }
}

#[test]
fn feasible_briefs_give_variants_the_check_passes() {
    for name in ["b01", "b02", "b03", "b09", "b10", "b11", "b12"] {
        let p = project(name);
        // The variants are in the language of the brief (PR 3.16).
        let _lang = sikkatu_model::lang::Scope::enter(sikkatu_model::lang::of_project(&p));
        let g = generate(&p, &Options::default()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(
            (1..=3).contains(&g.candidates.len()),
            "{name}: {}",
            g.candidates.len()
        );
        assert_eq!(g.zoned_by, "rules");
        // Each two variants differ: the sizes of their outlines, or rooms that hold a fifth
        // of the floor stand elsewhere (PR 3.15), whichever way they are turned (PR 3.19).
        for (i, a) in g.candidates.iter().enumerate() {
            for b in &g.candidates[i + 1..] {
                assert!(!same_house(a, b), "{name}: {} and {}", a.id, b.id);
            }
        }
        for (n, c) in g.candidates.iter().enumerate() {
            assert_eq!(c.id, format!("c{}", n + 1));
            let q = applied(&p, c);
            let (issues, _) = plan_issues(&q);
            let errors: Vec<_> = issues
                .iter()
                .filter(|i| i.severity == Severity::Error)
                .collect();
            assert!(errors.is_empty(), "{name} {}: {errors:?}", c.id);
            // The warnings of the check and the wishes left undone (PR 3.14).
            let mut all = issues.clone();
            all.extend(sikkatu_verify::brief_issues(&q));
            assert_eq!(c.issues, all, "{name} {}", c.id);
            // Every room of the program is there, with the storey the brief names.
            for r in &p.brief.program {
                let s = c.arch.spaces.iter().find(|s| s.id == r.id).unwrap();
                assert_eq!(s.kind, r.kind, "{name} {}", r.id);
            }
            // One stair in one place on every storey.
            let stairs: Vec<_> = c
                .arch
                .spaces
                .iter()
                .filter(|s| s.kind == RoomKind::Stair)
                .collect();
            assert_eq!(
                stairs.len(),
                if c.levels.len() > 1 {
                    c.levels.len()
                } else {
                    0
                }
            );
            assert!(stairs.windows(2).all(|w| w[0].contour == w[1].contour));
            assert!(!c.explain.is_empty() && (0.0..=1.0).contains(&c.score));
            assert!(c.arch.derived_from.is_some());
            // A stair between each two storeys, one roof; every hinged door says how it
            // swings, every opening has its type.
            assert_eq!(c.arch.stairs.len(), c.levels.len() - 1, "{name} {}", c.id);
            assert_eq!(c.arch.roofs.len(), 1, "{name} {}", c.id);
            for o in &c.arch.openings {
                let t = c.lib.opening_types.iter().find(|t| t.id == o.opening_type);
                let t = t.unwrap_or_else(|| panic!("{name} {}: {}", c.id, o.id));
                let hinged = t.operation == Some(Operation::Hinged);
                if o.kind == OpeningKind::Door && hinged {
                    assert!(o.swing.is_some(), "{name} {}: {}", c.id, o.id);
                }
            }
            // Under a shed roof and in the gables the walls of the top storey rise to the
            // slope; under a hip and below the top they keep the height of their storey.
            let top = c.levels.iter().max_by_key(|l| l.elevation_mm.0).unwrap();
            let raised = |w: &&sikkatu_model::Wall| {
                let h = c.levels.iter().find(|l| l.id == w.level).unwrap().height_mm;
                w.most_height() > h
            };
            let up: Vec<_> = c.arch.walls.iter().filter(raised).collect();
            assert!(up.iter().all(|w| w.level == top.id), "{name} {}", c.id);
            let roof = &c.arch.roofs[0];
            let rises = matches!(roof.kind, RoofKind::Shed | RoofKind::Gable);
            assert_eq!(!up.is_empty(), rises, "{name} {}: {:?}", c.id, roof.kind);
            // The roof of the brief, and what is said of it after its name.
            let wish = p.brief.roof.as_ref().map(|w| &w.value);
            let asked = wish.and_then(|w| match w.kind {
                RoofWishKind::Gable => Some(RoofKind::Gable),
                RoofWishKind::Hip => Some(RoofKind::Hip),
                RoofWishKind::Shed => Some(RoofKind::Shed),
                RoofWishKind::Flat => Some(RoofKind::Flat),
                RoofWishKind::Any => None,
            });
            // Over an L a hip, where the brief says nothing (PR 5.7).
            let usual = if c.outline.is_empty() {
                RoofKind::Shed
            } else {
                RoofKind::Hip
            };
            assert_eq!(roof.kind, asked.unwrap_or(usual), "{name} {}", c.id);
            if let Some(deg) = wish.and_then(|w| w.slope_deg) {
                assert_eq!(roof.slope_deg, deg, "{name} {}", c.id);
            }
            let edge = wish.and_then(|w| w.edge.as_ref()).and_then(|e| e.slope_deg);
            assert_eq!(roof.edge.map(|e| e.slope_deg), edge, "{name} {}", c.id);
            if let Some(o) = wish.and_then(|w| w.overhang_mm) {
                let face = sikkatu_model::program::plan_rules().wall_external_mm / 2;
                assert_eq!(roof.overhang_mm.0 - face, o.0, "{name} {}", c.id);
            }
            if let Some(most) = wish.and_then(|w| w.top_mm) {
                let top = sikkatu_verify::plan::roof_top(&q, roof);
                assert!(top <= most.0 as f64, "{name} {}: {top}", c.id);
            }
            let texts = &sikkatu_verify::plan::plan_texts().roof;
            let told = |t: &str| c.explain.contains(t.split('{').next().unwrap());
            let pitched = matches!(roof.kind, RoofKind::Gable | RoofKind::Hip);
            assert_eq!(
                told(&texts.ridge) || told(&texts.peak) || told(&texts.wings),
                pitched,
                "{}",
                c.explain
            );
            assert!(!c.explain.contains('{'), "{}", c.explain);
        }
    }
}

/// A house large enough for a yard comes with one too (PR 5.7), the last of three, when the brief
/// leaves its shape open: of one storey as an L, of two as a U whose wings are terraces; a
/// rectangle or that shape alone when the brief names it, none for a small house and for fewer
/// variants.
#[test]
fn a_large_house_comes_with_a_yard_too() {
    let house = |area: f64, storeys: u8, shape: Option<FootprintShape>| {
        let mut p = project("b01");
        let of = |(x, y): (i64, i64)| Xy::new(x * 1000, y * 1000);
        let land = [(0, 0), (30, 0), (30, 40), (0, 40)].map(of);
        p.site.boundary.as_mut().unwrap().value = land.to_vec();
        let source = p.site.boundary.as_ref().unwrap().source.clone();
        p.brief.total_area_m2 = Some(Fact::new(Real(area), source.clone()));
        p.brief.levels_count = Some(Fact::new(storeys, source.clone()));
        for r in &mut p.brief.program {
            r.level = serde_json::from_value(serde_json::json!("any")).unwrap();
        }
        p.brief.footprint = shape.map(|shape| {
            let v = Footprint {
                max_area_m2: None,
                max_side_mm: None,
                shape,
                yard: None,
            };
            Fact::new(v, source)
        });
        p
    };
    let ls = |p: &Project, variants: usize| -> Vec<bool> {
        let o = Options {
            variants,
            ..Options::default()
        };
        let g = generate(p, &o).unwrap();
        for (n, c) in g.candidates.iter().enumerate() {
            assert_eq!(c.id, format!("c{}", n + 1));
            let (issues, _) = plan_issues(&applied(p, c));
            assert!(issues.iter().all(|i| i.severity != Severity::Error));
        }
        g.candidates.iter().map(|c| !c.outline.is_empty()).collect()
    };
    let open = house(150.0, 1, None);
    assert_eq!(ls(&open, 3), [false, false, true]);
    // The two before it are those without it.
    let of = |p: &Project| generate(p, &Options::default()).unwrap().candidates;
    let (with, without) = (of(&open), of(&house(150.0, 1, Some(FootprintShape::Rect))));
    let arch =
        |v: &[Candidate]| -> Vec<_> { v[..2].iter().map(|c| c.arch.walls.clone()).collect() };
    assert_eq!(arch(&with), arch(&without));
    // It says how much more wall it takes than the first.
    let _lang = sikkatu_model::lang::Scope::enter(sikkatu_model::lang::of_project(&open));
    let walls = &sikkatu_verify::plan::plan_texts().corner.walls;
    let told = walls.split('{').next().unwrap();
    assert!(with[2].explain.contains(told), "{}", with[2].explain);
    assert_eq!(ls(&open, 2), [false, false]);
    assert_eq!(
        ls(&house(150.0, 1, Some(FootprintShape::L)), 3),
        [true, true, true]
    );
    assert_eq!(ls(&house(100.0, 1, None), 3), [false, false, false]);
    assert_eq!(ls(&house(150.0, 2, None), 3), [false, false, false]);
    let two = house(200.0, 2, None);
    assert_eq!(ls(&two, 3), [false, false, true]);
    assert_eq!(ls(&two, 2), [false, false]);
    let skies = |p: &Project| -> Vec<usize> {
        let of = |c: &Candidate| {
            let over = |s: &&sikkatu_model::Space| s.open_sky.is_some();
            applied(p, c).arch.spaces.iter().filter(over).count()
        };
        of_all(p).iter().map(of).collect()
    };
    fn of_all(p: &Project) -> Vec<Candidate> {
        generate(p, &Options::default()).unwrap().candidates
    }
    assert_eq!(skies(&two), [0, 0, 2]);
    let named = skies(&house(200.0, 2, Some(FootprintShape::U)));
    assert!(
        !named.is_empty() && named.iter().all(|n| *n == 2),
        "{named:?}"
    );
    assert_eq!(skies(&house(200.0, 2, Some(FootprintShape::Rect))), [0; 3]);
}

#[test]
fn the_same_seed_gives_the_same_bytes() {
    let p = project("b01");
    let a = candidates_json(&generate(&p, &Options::default()).unwrap());
    let b = candidates_json(&generate(&p, &Options::default()).unwrap());
    assert_eq!(a, b);
    // The bytes on x86_64; the tablet must give the same. A change of the generator or
    // its data changes them: the new value goes here in the same PR.
    assert_eq!(
        sha256_hex(a.as_bytes()).as_str(),
        "b71e087b6af7d8c45f0c163aa47d5dd0f59c343326d430d8bf0a29e12fc6dd2d",
        "the variants of b01 with seed 1 changed"
    );
    let other = Options {
        seed: 2,
        ..Options::default()
    };
    let c = generate(&p, &other).unwrap();
    assert!(!c.candidates.is_empty());
}

#[test]
fn infeasible_briefs_give_no_candidate_and_no_geometry() {
    // b07: five bedrooms, a living room, a kitchen and a garage on 8 x 10 m of land.
    let n = no_candidate(&project("b07"));
    assert_eq!(n.tried, 0);
    assert_eq!(n.issue.code.as_str(), "plan-no-candidate");
    assert!(n.violations.contains_key("plan-outside-buildable"));
    assert!(!n.relax.is_empty());
    // A plot 6.5 m wide: 2.5 m of land between the setbacks, less than a living room.
    let mut p = project("b01");
    p.site.boundary.as_mut().unwrap().value = vec![
        Xy::new(0, 0),
        Xy::new(6500, 0),
        Xy::new(6500, 60000),
        Xy::new(0, 60000),
    ];
    let n = no_candidate(&p);
    assert_eq!(n.tried, 0);
    // A bathroom of at most 4 m² that must share a door's wall with each of four
    // bedrooms.
    let mut p = project("b03");
    let bath = p
        .brief
        .program
        .iter()
        .position(|r| r.kind == RoomKind::Bathroom)
        .unwrap();
    p.brief.program[bath].area_m2.value.max = sikkatu_model::units::Real(4.0);
    let beds: Vec<_> = p
        .brief
        .program
        .iter()
        .filter(|r| r.kind == RoomKind::Bedroom)
        .map(|r| r.id.clone())
        .collect();
    for b in beds.iter().chain(beds.iter().take(1)) {
        p.brief.program[bath].adjacent.push(Adjacency {
            to: b.clone(),
            rel: AdjacencyRule::Must,
            source: Source::User {
                op: std::num::NonZeroU64::new(1).unwrap(),
                quote: "x".into(),
            },
        });
    }
    // The bathroom goes upstairs with the bedrooms (PR 3.15) and the search keeps the
    // rooms bound to it beside it: no layout at all.
    let n = no_candidate(&p);
    assert_eq!(n.tried, 0, "{n:?}");
    assert!(!n.relax.is_empty());
    // Storeys that cannot share one outline: 60 m² of living room downstairs, one
    // small study upstairs.
    let mut p = project("b02");
    p.brief
        .program
        .retain(|r| matches!(r.kind, RoomKind::Living | RoomKind::Office));
    let living = p
        .brief
        .program
        .iter()
        .position(|r| r.kind == RoomKind::Living)
        .unwrap();
    let a = &mut p.brief.program[living].area_m2.value;
    (a.min, a.target, a.max) = (
        sikkatu_model::units::Real(60.0),
        sikkatu_model::units::Real(60.0),
        sikkatu_model::units::Real(62.0),
    );
    let office = p
        .brief
        .program
        .iter()
        .position(|r| r.kind == RoomKind::Office)
        .unwrap();
    p.brief.program[office].level = sikkatu_model::ProgramLevel::Index(1);
    p.brief.total_area_m2 = None;
    let n = no_candidate(&p);
    assert_eq!(n.issue.code.as_str(), "plan-no-candidate");
    assert!(n.issue.ids.is_empty());
}

#[test]
fn a_zoning_of_an_agent() {
    let p = project("b03");
    let office = p
        .brief
        .program
        .iter()
        .find(|r| r.kind == RoomKind::Office)
        .unwrap()
        .id
        .clone();
    let z = Zoning {
        rooms: vec![ZoneRoom {
            id: office.clone(),
            level: 0,
        }],
    };
    let o = Options {
        zoning: Some(z),
        ..Options::default()
    };
    let g = generate(&p, &o).unwrap();
    assert_eq!(g.zoned_by, "agent");
    let c = &g.candidates[0];
    let lowest = &c.levels[0].id;
    let s = c.arch.spaces.iter().find(|s| s.id == office).unwrap();
    assert_eq!(&s.level, lowest);
    let bad = Options {
        zoning: Some(Zoning {
            rooms: vec![ZoneRoom {
                id: sikkatu_model::SpcId::new(99),
                level: 0,
            }],
        }),
        ..Options::default()
    };
    match generate(&p, &bad) {
        Err(Failure::Zoning(z)) => assert_eq!(z.reason, "zoning-room-unknown"),
        other => panic!("{:?}", other.map(|g| g.candidates.len())),
    }
    let high = Options {
        zoning: Some(Zoning {
            rooms: vec![ZoneRoom {
                id: office,
                level: 5,
            }],
        }),
        ..Options::default()
    };
    assert!(
        matches!(generate(&p, &high), Err(Failure::Zoning(z)) if z.reason == "zoning-level-out")
    );
}

/// b01 and b12 ask for two bedrooms and tell nothing between them: the variants give them
/// alike, not one of 8 m² beside one of 30 (`area_fit_zero`, PR 3.15; `twins`, PR 5.7).
#[test]
fn two_bedrooms_of_one_size_come_out_alike() {
    for name in ["b01", "b12"] {
        let g = generate(&project(name), &Options::default()).unwrap();
        for c in &g.candidates {
            let beds = (c.arch.spaces.iter()).filter(|s| s.kind == RoomKind::Bedroom);
            let beds: Vec<f64> = beds.map(|s| s.net_area_m2.0).collect();
            assert_eq!(beds.len(), 2);
            let (lo, hi) = (beds[0].min(beds[1]), beds[0].max(beds[1]));
            let most = if c.id == "c1" { 1.3 } else { 1.6 };
            assert!(hi <= lo * most, "{name} {}: {beds:?}", c.id);
        }
    }
}

/// A bathroom bound to a bedroom (`must`) follows it upstairs; the two put on different
/// storeys by the brief cannot share a wall, and the generator says so before any search
/// (PR 3.15).
#[test]
fn rooms_the_brief_binds_share_a_storey() {
    let mut p = project("b09");
    let bed = p
        .brief
        .program
        .iter()
        .position(|r| r.kind == RoomKind::Bedroom)
        .unwrap();
    let bath = p
        .brief
        .program
        .iter()
        .position(|r| r.kind == RoomKind::Bathroom)
        .unwrap();
    let to = p.brief.program[bed].id.clone();
    p.brief.program[bath].adjacent.push(Adjacency {
        to,
        rel: AdjacencyRule::Must,
        source: Source::User {
            op: std::num::NonZeroU64::new(1).unwrap(),
            quote: "the bathroom by the bedroom".into(),
        },
    });
    let prog = sikkatu_plan::zoning::program(&p, None).unwrap();
    assert_eq!(prog.rooms[bath].level, prog.rooms[bed].level);
    assert_eq!(prog.rooms[bed].level, 1);
    let g = generate(&p, &Options::default()).unwrap();
    assert!(!g.candidates.is_empty());
    // Both put by the brief on different storeys: refused at once.
    p.brief.program[bed].level = sikkatu_model::ProgramLevel::Index(1);
    p.brief.program[bath].level = sikkatu_model::ProgramLevel::Index(0);
    let n = no_candidate(&p);
    assert_eq!(n.tried, 0);
    assert_eq!(n.violations.get("program-mismatch"), Some(&1));
    let names = [&p.brief.program[bath].name, &p.brief.program[bed].name];
    assert!(
        names.iter().all(|x| n.relax[0].contains(x.as_str())),
        "{n:?}"
    );
    let text = serde_json::to_value(&n.issue).unwrap()["message"].clone();
    assert!(names
        .iter()
        .all(|x| text.as_str().unwrap().contains(x.as_str())));
}

/// A house of 400 m² of the rooms of b01: they fill no more even at their largest
/// areas, and the explanation of each variant says so (PR 3.15).
#[test]
fn a_house_its_rooms_cannot_fill_says_why() {
    let mut p = project("b01");
    p.brief.total_area_m2.as_mut().unwrap().value = sikkatu_model::units::Real(400.0);
    let g = generate(&p, &Options::default()).unwrap();
    let t = &sikkatu_verify::plan::plan_texts().area_short;
    let tail = t[t.find("{have}").unwrap() + "{have}".len()..].replace("{want}", "400");
    for c in &g.candidates {
        assert!(c.explain.contains(&tail), "{}: {}", c.id, c.explain);
    }
}
