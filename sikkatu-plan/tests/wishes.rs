// SPDX-License-Identifier: AGPL-3.0-or-later
//! The wishes of the brief the generator steers by since PR 3.15, on the briefs of
//! `tests/briefs/`: a second light, the area of the house, the facade of the windows.
//!
//! The brief of b09 (two storeys, about 160 m²) with its living room two storeys high:
//!
//! - the program gets an opening on the storey above the living room; the generator cuts
//!   it inside the living room, over at least `open_share` of it, and every variant
//!   passes the check `plan` without an error and leaves no wish of the brief undone;
//! - where the hall upstairs meets the opening, the wall is the guard of the gallery,
//!   1000 mm high; lower than `railing_mm` (900 mm) it is wrong;
//! - the living room has a second tier of windows upstairs, over its own, and they count
//!   for its daylight;
//! - no two neighbouring axes of the grid are farther apart than the hard limit of a
//!   span (here and in b03);
//! - without the wish the same plan has a hole in its upper storey and a wall too low;
//! - a wall moved upstairs keeps the opening walled, the guard as high and the roof over
//!   the opening; one that leaves floor with no room over no room two storeys high
//!   leaves a gap, which the check finds.
//!
//! The house reaches the area of the brief, a carport besides (b03).
//!
//! A bathroom of b09 the user wants with a window down to the floor on the front: the
//! best variant puts it on the side of the entrance and the window there.

use serde_json::Value;
use sikkatu_model::{
    Brief, Code, Facade, Fact, Glazing, GridDir, Mm, OpeningKind, Project, RoomKind, Severity,
    Side, Site, Source, Timestamp, Title, Uuid,
};
use sikkatu_plan::build::void_cells;
use sikkatu_plan::edit::move_wall;
use sikkatu_plan::{generate, Candidate, Options};
use sikkatu_verify::layout::{room_sides, wall_line};
use sikkatu_verify::plan::{daylight_mm2, levels_in_order};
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

/// The project a variant makes of `p`, ready for edits.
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
    q.arch.derived_from = Some(sikkatu_model::content_hash(&q.brief).unwrap());
    for prefix in ["wal", "opn", "grd", "spc"] {
        q.meta.next_id.insert(prefix.to_string(), 1000);
    }
    q.normalize();
    q
}

fn errors(q: &Project) -> Vec<(Code, Vec<String>)> {
    let (issues, _) = plan_issues(q);
    issues
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .map(|i| (i.code, i.ids.clone()))
        .collect()
}

fn undone(c: &Candidate) -> Vec<String> {
    c.issues
        .iter()
        .filter(|i| i.code == Code::BriefUnmet)
        .map(|i| i.message.clone())
        .collect()
}

/// b09 with its living room two storeys high, as the user said.
fn b09_second_light() -> Project {
    let mut p = project("b09");
    let living = p
        .brief
        .program
        .iter_mut()
        .find(|r| r.kind == RoomKind::Living)
        .unwrap();
    living.double_height = Some(Fact::new(
        true,
        Source::User {
            op: std::num::NonZeroU64::new(1).unwrap(),
            quote: "a living room two storeys high".into(),
        },
    ));
    p
}

/// No two neighbouring axes of the grid farther apart than the hard limit of a span:
/// between the lines of the walls of a large house the grid gets lines of its own.
fn spans_hold(c: &Candidate) -> bool {
    let hard = sikkatu_model::frame::frame_rules().span_hard_mm;
    [GridDir::X, GridDir::Y].iter().all(|&d| {
        let mut at: Vec<i64> = c
            .grid
            .iter()
            .filter(|a| a.dir == d)
            .map(|a| a.pos_mm.0)
            .collect();
        at.sort_unstable();
        at.windows(2).all(|w| w[1] - w[0] <= hard)
    })
}

fn area_mm2(c: &[sikkatu_model::Xy]) -> i128 {
    sikkatu_model::units::poly(c).area()
}

#[test]
fn a_second_light_is_cut_guarded_and_lit_from_above() {
    let p = b09_second_light();
    // The opening: a room of the program on the storey above the living room.
    let prog = sikkatu_plan::zoning::program(&p, None).unwrap();
    let living_at = p
        .brief
        .program
        .iter()
        .position(|r| r.kind == RoomKind::Living)
        .unwrap();
    let voids: Vec<_> = prog.rooms.iter().filter(|r| r.void_of.is_some()).collect();
    assert_eq!(voids.len(), 1);
    assert_eq!(voids[0].void_of, Some(living_at));
    assert_eq!(voids[0].level, prog.rooms[living_at].level + 1);

    let g = generate(&p, &Options::default()).unwrap();
    assert!(!g.candidates.is_empty());
    let rules = sikkatu_model::program::plan_rules();
    for c in &g.candidates {
        let q = applied(&p, c);
        assert_eq!(errors(&q), Vec::new(), "{}", c.id);
        assert_eq!(undone(c), Vec::<String>::new(), "{}", c.id);
        assert!(spans_hold(c), "{}", c.id);
        let order = levels_in_order(&q);
        let (low, up) = (order[0].id.clone(), order[1].id.clone());
        let living = q
            .arch
            .spaces
            .iter()
            .find(|s| s.kind == RoomKind::Living)
            .unwrap();
        assert_eq!(living.level, low, "{}", c.id);
        // The opening over at least `open_share` of the living room.
        let open: i128 = void_cells(&q, &up).iter().map(|r| r.area()).sum();
        let share = open as f64 / area_mm2(&living.contour) as f64;
        assert!(
            share >= sikkatu_verify::brief::open_share() - 1e-9,
            "{}: {share}",
            c.id
        );
        // The guard of the gallery.
        let guards: Vec<String> = q
            .arch
            .walls
            .iter()
            .filter(|w| w.level == up && w.height_mm.0 == rules.gallery_guard_mm)
            .map(|w| w.id.to_string())
            .collect();
        assert!(!guards.is_empty(), "{}", c.id);
        // The second tier: windows upstairs along the living room, counted for it.
        let sides = room_sides(&living.contour);
        let upper: Vec<String> = q
            .arch
            .openings
            .iter()
            .filter(|o| o.kind == OpeningKind::Window)
            .filter(|o| {
                q.arch.walls.iter().any(|w| {
                    w.id == o.host
                        && w.level == up
                        && w.external
                        && wall_line(w).is_some_and(|l| {
                            sides.iter().any(|s| {
                                s.along_x == l.along_x
                                    && s.pos == l.pos
                                    && s.lo <= l.lo
                                    && l.hi <= s.hi
                            })
                        })
                })
            })
            .map(|o| o.id.to_string())
            .collect();
        assert!(!upper.is_empty(), "{}", c.id);
        let mut lower_only = q.clone();
        lower_only
            .arch
            .openings
            .retain(|o| !upper.contains(&o.id.to_string()));
        assert!(daylight_mm2(&q, living) > daylight_mm2(&lower_only, living));
    }

    let q = applied(&p, &g.candidates[0]);
    let up = levels_in_order(&q)[1].id.clone();
    // A guard lower than the railing.
    let mut low = q.clone();
    let guard = low
        .arch
        .walls
        .iter_mut()
        .find(|w| w.level == up && w.height_mm.0 == rules.gallery_guard_mm)
        .unwrap();
    guard.height_mm = Mm(800);
    let id = guard.id.to_string();
    assert!(errors(&low).contains(&(Code::WallHeightMismatch, vec![id])));
    // Without the wish the opening is a hole in the storey and the guard a wall too low.
    let mut plain = q.clone();
    for r in plain.brief.program.iter_mut() {
        r.double_height = None;
    }
    let found = errors(&plain);
    assert!(
        found
            .iter()
            .any(|(code, _)| matches!(code, Code::PlanGap | Code::PlanFootprintMismatch)),
        "{found:?}"
    );
    assert!(found
        .iter()
        .any(|(code, _)| *code == Code::WallHeightMismatch));
    // A partition upstairs moved: the walls round the opening drawn anew, the guard as
    // high, the roof over it. A move that leaves floor without a room over no room two
    // storeys high is a gap the check finds (an edit with an error is rolled back).
    let whole = [
        Code::WallMissing,
        Code::WallHeightMismatch,
        Code::RoofMisplaced,
    ];
    let guards = |q: &Project| {
        q.arch
            .walls
            .iter()
            .filter(|w| w.level == up && w.height_mm.0 == rules.gallery_guard_mm)
            .count()
    };
    let walls: Vec<_> = q
        .arch
        .walls
        .iter()
        .filter(|w| w.level == up && !w.external)
        .map(|w| w.id.clone())
        .collect();
    let mut moved = 0;
    for id in &walls {
        for step in [-600, -300, 300, 600] {
            let mut e = q.clone();
            if move_wall(&mut e, id, step).is_err() {
                continue;
            }
            let found = errors(&e);
            assert!(
                !found.iter().any(|(code, _)| whole.contains(code)),
                "{id} {step}: {found:?}"
            );
            assert!(!void_cells(&e, &up).is_empty());
            if found.is_empty() {
                assert!(guards(&e) > 0, "{id} {step}");
                moved += 1;
            }
        }
    }
    assert!(moved > 0);
}

#[test]
fn the_house_reaches_the_area_of_the_brief() {
    // b03: about 150 m² on two storeys and a carport, which is no area of the house.
    let p = project("b03");
    let g = generate(&p, &Options::default()).unwrap();
    for c in &g.candidates {
        let q = applied(&p, c);
        let area = sikkatu_verify::brief::house_area_m2(&q);
        assert!((area - 150.0).abs() <= 0.15 * 150.0, "{}: {area}", c.id);
        assert!(spans_hold(c), "{}", c.id);
        assert_eq!(undone(c), Vec::<String>::new(), "{}", c.id);
    }
}

#[test]
fn a_window_down_to_the_floor_goes_on_the_facade_named() {
    let mut p = project("b09");
    let bath = p
        .brief
        .program
        .iter_mut()
        .find(|r| r.kind == RoomKind::Bathroom)
        .unwrap();
    bath.glazing = Some(Fact::new(
        Glazing {
            share: None,
            to_floor: Some(true),
            operation: None,
            side: Some(Facade::Front),
        },
        Source::User {
            op: std::num::NonZeroU64::new(1).unwrap(),
            quote: "a window down to the floor on the front".into(),
        },
    ));
    let id = bath.id.clone();
    let g = generate(&p, &Options::default()).unwrap();
    let c = &g.candidates[0];
    assert_eq!(undone(c), Vec::<String>::new());
    let q = applied(&p, c);
    let entry = sikkatu_plan::footprint::entry_side(&q);
    let s = q.arch.spaces.iter().find(|s| s.id == id).unwrap();
    let sides = room_sides(&s.contour);
    // A window from the floor in an outside wall along the room on the side of the
    // entrance.
    let fp = c.footprint;
    let on_entry = |l: &sikkatu_verify::layout::WallLine| match entry {
        Side::S => l.along_x && l.pos == fp[1],
        Side::N => l.along_x && l.pos == fp[3],
        Side::W => !l.along_x && l.pos == fp[0],
        Side::E => !l.along_x && l.pos == fp[2],
    };
    assert!(q.arch.openings.iter().any(|o| {
        o.kind == OpeningKind::Window
            && o.sill_mm.0 == 0
            && q.arch.walls.iter().any(|w| {
                w.id == o.host
                    && w.level == s.level
                    && w.external
                    && wall_line(w).is_some_and(|l| {
                        on_entry(&l)
                            && sides.iter().any(|sd| {
                                sd.along_x == l.along_x
                                    && sd.pos == l.pos
                                    && sd.lo <= l.lo
                                    && l.hi <= sd.hi
                            })
                    })
            })
    }));
}
