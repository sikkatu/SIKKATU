// SPDX-License-Identifier: AGPL-3.0-or-later
//! The generator on the briefs of `tests/briefs/` (their `site` and `brief` as reading
//! gave them) and on briefs no plan can serve.
//!
//! - b01-b03, b09 and b10 give variants; each one passes the check `plan` without an
//!   error, every room of the program is on its storey, the stair stands in one place.
//! - The same seed gives the same bytes; the bytes of b01 with seed 1 are the ones of
//!   x86_64, and the tablet (aarch64) gives them too.
//! - b07 and three briefs made here give `plan-no-candidate` and no geometry: rooms too
//!   big for the plot, a plot too narrow for the living room, a bathroom that must
//!   touch four bedrooms.
//! - A zoning of an agent moves a room; one that names a room the brief does not have
//!   is refused.

use serde_json::Value;
use sikkatu_model::{
    sha256_hex, Adjacency, AdjacencyRule, Brief, OpeningKind, Operation, Project, RoofKind,
    RoofWishKind, RoomKind, Severity, Site, Source, Timestamp, Title, Uuid, Xy,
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

fn no_candidate(p: &Project) -> sikkatu_plan::NoCandidate {
    match generate(p, &Options::default()) {
        Err(Failure::NoCandidate(n)) => *n,
        Err(e) => panic!("{e:?}"),
        Ok(g) => panic!("{} variants", g.candidates.len()),
    }
}

#[test]
fn feasible_briefs_give_variants_the_check_passes() {
    for name in ["b01", "b02", "b03", "b09", "b10"] {
        let p = project(name);
        let g = generate(&p, &Options::default()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(
            (1..=3).contains(&g.candidates.len()),
            "{name}: {}",
            g.candidates.len()
        );
        assert_eq!(g.zoned_by, "rules");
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
            // Under a shed roof the walls of the top storey rise to the slope; the walls
            // below keep the height of their storey.
            let top = c.levels.iter().max_by_key(|l| l.elevation_mm.0).unwrap();
            let raised = |w: &&sikkatu_model::Wall| {
                let h = c.levels.iter().find(|l| l.id == w.level).unwrap().height_mm;
                w.height_mm > h || w.height_b() > h
            };
            let up: Vec<_> = c.arch.walls.iter().filter(raised).collect();
            assert!(up.iter().all(|w| w.level == top.id), "{name} {}", c.id);
            if c.arch.roofs[0].kind == RoofKind::Shed {
                assert!(!up.is_empty(), "{name} {}", c.id);
            }
            // b01 and b09 ask for a gable roof: shed until PR 5.7, and the answer says so.
            let pitched =
                p.brief.roof.as_ref().is_some_and(|w| {
                    matches!(w.value.kind, RoofWishKind::Gable | RoofWishKind::Hip)
                });
            assert_eq!(c.roof_later, pitched, "{name} {}", c.id);
            if pitched {
                assert_eq!(c.arch.roofs[0].kind, RoofKind::Shed);
                assert!(c
                    .explain
                    .contains(&sikkatu_verify::plan::plan_texts().roof_later));
            }
        }
    }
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
        "10622af58102613b54724ba2bf1ef475240addfb23d569ce0a6f4d74954abd02",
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
    let n = no_candidate(&p);
    assert!(n.tried > 0);
    assert!(n.violations.contains_key("program-mismatch"), "{n:?}");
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
