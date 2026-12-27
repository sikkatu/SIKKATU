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
//!
//! Since the part c of PR 3.15: the storeys as high as the brief says; every wish of the
//! user's words with what the plan does with it (met, not met, not checked), and a
//! sentence for the ones the program does not check; a plot shaped like an L, where the
//! outline fits in one arm of it only.
//!
//! Since the part b of PR 3.15: windows across one side of a room, the front, and windows
//! on two sides of another.
//!
//! Since PR 3.16: the names a plan adds in each of the five languages, the door of a
//! terrace, the windows of a gym. The second lights of the variants of b09 differ: an
//! opening shaped like an L with a balcony in its corner among them, each two of another
//! form, other proportions or another area; the explanation names the opening; one enters
//! through the hall; a wall moved beside any of them keeps the opening walled and guarded.

use serde_json::Value;
use sikkatu_model::{
    Brief, Code, Facade, Fact, Glazing, GridDir, Mm, OpeningKind, Project, Real, RoomKind,
    Severity, Side, Site, Source, Timestamp, Title, Uuid, Xy,
};
use sikkatu_plan::build::{void_cells, void_contours};
use sikkatu_plan::edit::move_wall;
use sikkatu_plan::{generate, Candidate, Options};
use sikkatu_verify::brief::WishStatus;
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
        // The first variant does all the user asked; a further one may stand on a larger
        // floor, which it says (PR 3.16).
        assert!(undone(c).len() <= usize::from(c.id != "c1"), "{}", c.id);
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
    for c in &g.candidates {
        moves_keep_the_opening(&applied(&p, c), &c.id);
    }

    // The second lights of the variants are not one and the same (PR 3.16).
    let contour = |c: &Candidate| -> Vec<sikkatu_model::Xy> {
        let q = applied(&p, c);
        let up = levels_in_order(&q)[1].id.clone();
        let mut at = void_contours(&q, &up);
        assert_eq!(at.len(), 1, "{}", c.id);
        at.remove(0)
    };
    let contours: Vec<Vec<sikkatu_model::Xy>> = g.candidates.iter().map(contour).collect();
    assert!(contours.len() > 1);
    // Of five there are rectangles and one with a corner cut off.
    let five = Options {
        variants: 5,
        ..Options::default()
    };
    let five = generate(&p, &five).unwrap();
    let corners: Vec<usize> = five.candidates.iter().map(|c| contour(c).len()).collect();
    assert!(corners.contains(&4) && corners.contains(&6), "{corners:?}");
    let ratio = |c: &[sikkatu_model::Xy]| {
        let side = |v: Vec<i64>| (v.iter().max().unwrap() - v.iter().min().unwrap()) as f64;
        let (w, d) = (
            side(c.iter().map(|q| q.0 .0).collect()),
            side(c.iter().map(|q| q.1 .0).collect()),
        );
        w.max(d) / w.min(d)
    };
    let far = |a: f64, b: f64| a.max(b) >= 1.25 * a.min(b);
    for (i, a) in contours.iter().enumerate() {
        for b in &contours[i + 1..] {
            assert!(
                a.len() != b.len()
                    || far(ratio(a), ratio(b))
                    || far(area_mm2(a) as f64, area_mm2(b) as f64),
                "{a:?} {b:?}"
            );
        }
    }
    for (c, at) in g.candidates.iter().zip(&contours) {
        let form = if at.len() == 4 {
            "rectangular"
        } else {
            "L-shaped"
        };
        assert!(
            c.explain.contains("Open to below over") && c.explain.contains(form),
            "{}",
            c.explain
        );
        // The entrance leads into the hall, not past it into the high room.
        let q = applied(&p, c);
        let ground = levels_in_order(&q)[0].id.clone();
        let door = q
            .arch
            .openings
            .iter()
            .find(|o| {
                o.kind == OpeningKind::Door
                    && q.arch
                        .walls
                        .iter()
                        .any(|w| w.id == o.host && w.external && w.level == ground)
            })
            .unwrap();
        let wall = q.arch.walls.iter().find(|w| w.id == door.host).unwrap();
        let hall = q
            .arch
            .spaces
            .iter()
            .find(|s| s.kind == RoomKind::Hall && s.level == ground)
            .unwrap();
        let line = wall_line(wall).unwrap();
        assert!(
            room_sides(&hall.contour)
                .iter()
                .any(|s| s.along_x == line.along_x && s.pos == line.pos),
            "{}",
            c.id
        );
    }
}

/// A partition upstairs moved: the walls round the opening drawn anew, the guard as high,
/// the roof over it. A move that leaves floor without a room over no room two storeys high
/// is a gap the check finds (an edit with an error is rolled back).
fn moves_keep_the_opening(q: &Project, name: &str) {
    let rules = sikkatu_model::program::plan_rules();
    let up = levels_in_order(q)[1].id.clone();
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
        for step in [-600, -300, -100, 100, 300, 600] {
            let mut e = q.clone();
            if move_wall(&mut e, id, step).is_err() {
                continue;
            }
            let found = errors(&e);
            assert!(
                !found.iter().any(|(code, _)| whole.contains(code)),
                "{name} {id} {step}: {found:?}"
            );
            assert!(!void_cells(&e, &up).is_empty());
            if found.is_empty() {
                assert!(guards(&e) > 0, "{name} {id} {step}");
                moved += 1;
            }
        }
    }
    assert!(moved > 0, "{name}");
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
            sides: None,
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

/// A bedroom of b09 glazed down to the floor across one side, the front, and another
/// with windows on two sides: the first has its glass on the front only, over most of
/// it; the second sits in a corner with windows on both its outside sides (PR 3.15).
#[test]
fn windows_across_one_side_and_on_two() {
    let mut p = project("b09");
    let wish = |share: Option<f64>, to_floor: Option<bool>, side, sides| {
        Some(Fact::new(
            Glazing {
                share: share.map(sikkatu_model::Real),
                to_floor,
                operation: None,
                side,
                sides: Some(sides),
            },
            user("a window as wide as one side of the room"),
        ))
    };
    let beds: Vec<usize> = p
        .brief
        .program
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind == RoomKind::Bedroom)
        .map(|(i, _)| i)
        .collect();
    p.brief.program[beds[0]].glazing = wish(Some(1.0), Some(true), Some(Facade::Front), 1);
    p.brief.program[beds[1]].glazing = wish(None, None, None, 2);
    let (one, two) = (
        p.brief.program[beds[0]].id.clone(),
        p.brief.program[beds[1]].id.clone(),
    );
    let g = generate(&p, &Options::default()).unwrap();
    let c = &g.candidates[0];
    assert_eq!(undone(c), Vec::<String>::new());
    let status = |id: &sikkatu_model::SpcId, what: &str| {
        c.wishes
            .iter()
            .find(|w| w.requirement == what && w.ids == [id.to_string()])
            .map(|w| w.status)
    };
    assert_eq!(status(&one, "sides"), Some(WishStatus::Met));
    assert_eq!(status(&one, "share"), Some(WishStatus::Met));
    assert_eq!(status(&two, "sides"), Some(WishStatus::Met));
    // The windows of the first down to the floor, all of them in its front walls.
    let q = applied(&p, c);
    let entry = sikkatu_plan::footprint::entry_side(&q);
    let fp = c.footprint;
    let on_entry = |l: &sikkatu_verify::layout::WallLine| match entry {
        Side::S => l.along_x && l.pos == fp[1],
        Side::N => l.along_x && l.pos == fp[3],
        Side::W => !l.along_x && l.pos == fp[0],
        Side::E => !l.along_x && l.pos == fp[2],
    };
    let s = q.arch.spaces.iter().find(|s| s.id == one).unwrap();
    let sides = room_sides(&s.contour);
    let along = |l: &sikkatu_verify::layout::WallLine| {
        sides
            .iter()
            .any(|sd| sd.along_x == l.along_x && sd.pos == l.pos && sd.lo <= l.lo && l.hi <= sd.hi)
    };
    let low: Vec<bool> = q
        .arch
        .openings
        .iter()
        .filter(|o| o.kind == OpeningKind::Window && o.sill_mm.0 == 0)
        .filter_map(|o| {
            let w = q.arch.walls.iter().find(|w| w.id == o.host)?;
            let l = wall_line(w)?;
            (w.level == s.level && w.external && along(&l)).then(|| on_entry(&l))
        })
        .collect();
    assert!(!low.is_empty() && low.iter().all(|&f| f), "{low:?}");
}

fn user(quote: &str) -> Source {
    Source::User {
        op: std::num::NonZeroU64::new(1).unwrap(),
        quote: quote.into(),
    }
}

/// Storeys of 3 m as the user says: the levels, the stair and the wish (PR 3.15).
#[test]
fn the_storeys_are_as_high_as_the_brief_says() {
    let mut p = project("b09");
    p.brief.storey_height_mm = Some(Fact::new(Mm(3000), user("ceilings three metres")));
    let g = generate(&p, &Options::default()).unwrap();
    for c in &g.candidates {
        assert!(c.levels.iter().all(|l| l.height_mm == Mm(3000)), "{}", c.id);
        let q = applied(&p, c);
        assert_eq!(errors(&q), Vec::new(), "{}", c.id);
        let w = c.wishes.iter().find(|w| w.requirement == "storey_height");
        assert_eq!(w.map(|w| w.status), Some(WishStatus::Met), "{}", c.id);
    }
}

/// Every wish of the user's words and what the variant does with it; the ones the program
/// does not check (a note, a feature) in a sentence of their own (PR 3.15).
#[test]
fn every_wish_has_its_outcome() {
    // A feature is named as the summary names it, in the language of the brief (PR 3.16).
    const POOL: &str = "a pool";
    let mut p = project("b09");
    p.brief.notes.push(Fact::new(
        "solar panels on the roof".to_string(),
        user("we want solar panels"),
    ));
    p.brief
        .features
        .push(Fact::new("pool".to_string(), user("a pool in the garden")));
    p.brief
        .refused_rooms
        .push(Fact::new(RoomKind::Office, user("no study")));
    let _lang = sikkatu_model::lang::Scope::enter(sikkatu_model::lang::of_project(&p));
    let g = generate(&p, &Options::default()).unwrap();
    let c = &g.candidates[0];
    let status = |what: &str| {
        c.wishes
            .iter()
            .filter(|w| w.requirement == what)
            .map(|w| w.status)
            .collect::<Vec<_>>()
    };
    assert!(status("note").iter().all(|&s| s == WishStatus::Unchecked));
    assert!(status("feature")
        .iter()
        .all(|&s| s == WishStatus::Unchecked));
    assert!(c
        .wishes
        .iter()
        .any(|w| w.requirement == "feature" && w.detail.as_deref() == Some(POOL)));
    assert!(status("refused").iter().all(|&s| s == WishStatus::Met));
    let note = c
        .wishes
        .iter()
        .find(|w| w.requirement == "note" && w.quote == "we want solar panels")
        .unwrap();
    assert_eq!(note.status, WishStatus::Unchecked);
    assert_eq!(note.quote, "we want solar panels");
    assert_eq!(note.detail.as_deref(), Some("solar panels on the roof"));
    // The words the user said, each with its outcome; the area of the house among them.
    for w in &c.wishes {
        assert!(!w.quote.is_empty(), "{w:?}");
    }
    let said_area = p
        .brief
        .total_area_m2
        .as_ref()
        .is_some_and(|f| matches!(f.source, Source::User { .. }));
    assert_eq!(status("area").len(), usize::from(said_area));
    let sentence = sikkatu_verify::brief::unchecked_sentence(&c.wishes).unwrap();
    assert!(sentence.contains("solar panels on the roof") && sentence.contains(POOL));
    assert!(c.explain.ends_with(&sentence), "{}", c.explain);
}

/// A plot like an L, 16 m wide in the arm of the entrance and 16 m across the top: the
/// middle of its bounds and the middle of the entrance side lie off the land, the house
/// stands in an arm (PR 3.15).
#[test]
fn a_house_on_a_plot_shaped_like_an_l() {
    let mut p = project("b01");
    let b = p.site.boundary.as_mut().unwrap();
    b.value = vec![
        Xy::new(0, 0),
        Xy::new(16000, 0),
        Xy::new(16000, 20000),
        Xy::new(40000, 20000),
        Xy::new(40000, 36000),
        Xy::new(0, 36000),
    ];
    p.site.setbacks.as_mut().unwrap().value = vec![Mm(2000); 6];
    let g = generate(&p, &Options::default()).unwrap();
    assert!(!g.candidates.is_empty());
    let region = sikkatu_plan::footprint::buildable(&p).unwrap();
    for c in &g.candidates {
        let q = applied(&p, c);
        assert_eq!(errors(&q), Vec::new(), "{}", c.id);
        // The outline with its outside walls.
        let h = sikkatu_model::program::plan_rules().wall_external_mm / 2;
        let [x0, y0, x1, y1] = c.footprint;
        let r = sikkatu_geom::ortho::Rect::new(x0 - h, y0 - h, x1 + h, y1 + h);
        let out = sikkatu_geom::difference(&r.poly(), &region.shapes[0].outer).unwrap();
        assert_eq!(out.area(), 0, "{}", c.id);
    }
}

/// What a plan adds of its own is in the language of the project (PR 3.16): the names of
/// the storeys, the halls and the types of doors; the hall upstairs in Chinese is not an
/// entrance hall.
#[test]
fn what_a_plan_adds_is_named_in_the_language_of_the_project() {
    for l in sikkatu_model::Lang::ALL {
        let mut p = project("b02");
        p.brief.lang = Some(l);
        let g = generate(&p, &Options::default()).unwrap();
        // The texts of this thread are the Russian ones again after the call.
        assert_eq!(sikkatu_model::lang::current(), sikkatu_model::Lang::Ru);
        let c = &g.candidates[0];
        let _lang = sikkatu_model::lang::Scope::enter(l);
        let t = sikkatu_verify::plan::plan_texts();
        let doors = &sikkatu_model::catalog::opening_rules().types;
        for (i, lv) in c.levels.iter().enumerate() {
            assert_eq!(lv.name, t.level_name.replace("{n}", &(i + 1).to_string()));
            let hall = c
                .arch
                .spaces
                .iter()
                .find(|s| s.level == lv.id && s.kind == RoomKind::Hall)
                .unwrap();
            let want = if i == 0 {
                &t.hall_name
            } else {
                &t.hall_up_name
            };
            assert_eq!(&hall.name, want, "{l}");
        }
        for ty in &c.lib.opening_types {
            let known = doors.iter().any(|d| d.name(l) == ty.name) || ty.custom;
            assert!(known, "{l}: {}", ty.name);
        }
    }
}

/// A terrace has a door from the house whatever room lies beside it, and a room of kind
/// `other` as large as a gym has the windows of a living room, though no norm asks for
/// either (PR 3.16).
#[test]
fn a_terrace_has_a_door_and_a_gym_has_windows() {
    let p = project("b10");
    let g = generate(&p, &Options::default()).unwrap();
    for c in &g.candidates {
        let q = applied(&p, c);
        let terrace = q
            .arch
            .spaces
            .iter()
            .find(|s| s.kind == RoomKind::Terrace)
            .unwrap();
        let on: Vec<_> = room_sides(&terrace.contour);
        let opens = q.arch.openings.iter().any(|o| {
            let w = q.arch.walls.iter().find(|w| w.id == o.host).unwrap();
            let l = wall_line(w).unwrap();
            let (a, b) = l.span_of(o);
            o.kind == OpeningKind::Door
                && w.level == terrace.level
                && on
                    .iter()
                    .any(|s| s.along_x == l.along_x && s.pos == l.pos && s.lo <= a && b <= s.hi)
        });
        assert!(opens, "{}", c.id);
    }
    let mut p = project("b01");
    let kitchen = p
        .brief
        .program
        .iter()
        .position(|r| r.kind == RoomKind::Kitchen)
        .unwrap();
    let mut gym = p.brief.program[kitchen].clone();
    gym.id = sikkatu_model::SpcId::new(90);
    gym.kind = RoomKind::Other;
    gym.name = "Gym".to_string();
    gym.adjacent.clear();
    (
        gym.area_m2.value.min,
        gym.area_m2.value.target,
        gym.area_m2.value.max,
    ) = (Real(12.0), Real(20.0), Real(30.0));
    p.brief.program.push(gym);
    p.brief.total_area_m2 = None;
    let g = generate(&p, &Options::default()).unwrap();
    for c in &g.candidates {
        let q = applied(&p, c);
        let gym = q.arch.spaces.iter().find(|s| s.name == "Gym").unwrap();
        let outside = sikkatu_verify::layout::room_sides(&gym.contour)
            .iter()
            .any(|s| {
                q.arch.walls.iter().any(|w| {
                    w.external
                        && wall_line(w).is_some_and(|l| {
                            l.along_x == s.along_x && l.pos == s.pos && l.lo < s.hi && s.lo < l.hi
                        })
                })
            });
        assert!(!outside || daylight_mm2(&q, gym) > 0, "{}", c.id);
    }
}
