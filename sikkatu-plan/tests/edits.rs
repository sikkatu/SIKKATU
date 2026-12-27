// SPDX-License-Identifier: AGPL-3.0-or-later
//! The local edits on plans of the generator (PR 3.14): the walls follow the rooms.
//!
//! - A part of the outline moved: the piece of a partition that comes to face the
//!   outside is an outside wall, the outline stays closed, the doors and windows stay
//!   where they were, the new line gets its axis, and a pitched roof over an outline
//!   that is no longer a rectangle is flat (b01).
//! - The whole side of the outline moved out in two edits: the roof the brief asks for is
//!   back over the rectangle, a gable, with the walls under it raised anew (PR 5.7); the old
//!   line loses its axis (b01).
//! - A wall of the outline moves on every storey, so the storeys keep one outline (b02).
//! - A room that comes to the stair gets the wall a hall did not have (b02).
//! - An opening no wall would hold whole refuses the edit and is named (b01).

use std::collections::BTreeMap;

use serde_json::Value;
use sikkatu_model::{
    content_hash, validate, Code, Material, OpeningType, Project, RoofKind, Severity, SpcId,
    Timestamp, Title, Uuid, WalId, WallType,
};
use sikkatu_plan::edit::{move_wall, swap_rooms};
use sikkatu_verify::layout::wall_line;
use sikkatu_verify::plan_issues;

/// The plan of `tests/plans/edits-<name>.json` (a variant of the generator of PR 3.16, kept
/// as it was: a better search moves the walls these tests name) in the project of its brief,
/// with the counters of the model above every number in use.
fn planned(name: &str) -> Project {
    let read = |path: String| -> Value {
        let text =
            std::fs::read_to_string(format!("{}/../{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        serde_json::from_str(&text).unwrap()
    };
    let b = read(format!("tests/briefs/{name}.brief.json"));
    let g = read(format!("tests/plans/edits-{name}.json"));
    let c = &g["candidates"][0];
    let mut p = Project::new(
        Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        Title::parse(name).unwrap(),
        Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
    );
    let de = |v: &Value| v.clone();
    p.site = serde_json::from_value(de(&b["site"])).unwrap();
    p.brief = serde_json::from_value(de(&b["brief"])).unwrap();
    p.levels = serde_json::from_value(de(&c["levels"])).unwrap();
    p.grid = serde_json::from_value(de(&c["grid"])).unwrap();
    let lib = &c["lib"];
    p.lib.materials = serde_json::from_value::<Vec<Material>>(de(&lib["materials"])).unwrap();
    p.lib.wall_types = serde_json::from_value::<Vec<WallType>>(de(&lib["wall_types"])).unwrap();
    p.lib.opening_types =
        serde_json::from_value::<Vec<OpeningType>>(de(&lib["opening_types"])).unwrap();
    p.arch = serde_json::from_value(de(&c["arch"])).unwrap();
    p.arch.derived_from = Some(content_hash(&p.brief).unwrap());
    let max = |ns: Vec<u64>| ns.into_iter().max().unwrap_or(0) + 1;
    for (prefix, n) in [
        ("lvl", max(p.levels.iter().map(|x| x.id.number()).collect())),
        ("grd", max(p.grid.iter().map(|x| x.id.number()).collect())),
        (
            "spc",
            max(p.arch.spaces.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "wal",
            max(p.arch.walls.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "opn",
            max(p.arch.openings.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "otp",
            max(p.lib.opening_types.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "wtp",
            max(p.lib.wall_types.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "mat",
            max(p.lib.materials.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "str",
            max(p.arch.stairs.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "rof",
            max(p.arch.roofs.iter().map(|x| x.id.number()).collect()),
        ),
    ] {
        p.meta.next_id.insert(prefix.to_string(), n);
    }
    p.normalize();
    p
}

/// Each opening: the axis of its wall, its line and twice its middle along the line.
fn places(p: &Project) -> BTreeMap<String, (bool, i64, i64)> {
    p.arch
        .openings
        .iter()
        .map(|o| {
            let w = p.arch.walls.iter().find(|w| w.id == o.host).unwrap();
            let l = wall_line(w).unwrap();
            let (a, b) = l.span_of(o);
            (o.id.to_string(), (l.along_x, l.pos, a + b))
        })
        .collect()
}

fn wall(p: &Project, id: u64) -> &sikkatu_model::Wall {
    p.arch
        .walls
        .iter()
        .find(|w| w.id == WalId::new(id))
        .unwrap()
}

/// The codes of the errors of the model and of the plan.
fn errors(p: &Project) -> Vec<Code> {
    let mut v: Vec<Code> = validate(p)
        .into_iter()
        .chain(plan_issues(p).0)
        .filter(|i| i.severity == Severity::Error && i.code != Code::OriginMissing)
        .map(|i| i.code)
        .collect();
    v.sort();
    v.dedup();
    v
}

#[test]
fn a_part_of_the_outline_moved_gets_a_return_wall() {
    let mut p = planned("b01");
    let before = places(&p);
    assert_eq!(p.arch.roofs[0].kind, RoofKind::Shed);
    // The west wall of the hall (x = 4600, y 2100 to 5300) goes in by 100 mm.
    let done = move_wall(&mut p, &WalId::new(1), 100).unwrap();
    let w1 = wall_line(wall(&p, 1)).unwrap();
    assert_eq!(
        (w1.along_x, w1.pos, w1.lo, w1.hi),
        (false, 4700, 2100, 5300)
    );
    // The partition under the bedroom keeps its id from the new corner on; the 100 mm
    // the bedroom has to the outside now is an outside wall.
    let w15 = wall_line(wall(&p, 15)).unwrap();
    assert_eq!((w15.pos, w15.lo, w15.hi), (5300, 4700, 7600));
    assert!(!wall(&p, 15).external);
    let ret = p
        .arch
        .walls
        .iter()
        .find(|w| wall_line(w).is_some_and(|l| l.along_x && l.pos == 5300 && l.lo == 4600))
        .unwrap();
    assert!(ret.external);
    assert_eq!(wall_line(ret).unwrap().hi, 4700);
    // The outline is closed, no wall is off the grid, no opening has moved but the ones
    // of the wall that moved, and those only across.
    assert_eq!(errors(&p), Vec::<Code>::new());
    let after = places(&p);
    for (id, (ax, pos, mid)) in &before {
        let (bx, bpos, bmid) = after[id];
        assert_eq!((ax, mid), (&bx, &bmid), "{id}");
        assert!(bpos == *pos || (*pos == 4600 && bpos == 4700), "{id}");
    }
    assert!(p.grid.iter().any(|g| g.pos_mm.0 == 4700));
    // An outline with a jog under a roof of slopes: they follow it (PR 5.7), and the walls
    // reach them, as the check has seen.
    assert!(!done.roof_flat);
    let roof = &p.arch.roofs[0];
    assert_eq!((roof.kind, roof.id.as_str()), (RoofKind::Gable, "rof-1"));
    assert!(roof.planes.len() > 2, "{}", roof.planes.len());
}

#[test]
fn the_whole_side_moved_gets_the_roof_of_the_brief() {
    // A plan from before the gables: a shed roof stands over it.
    let mut p = planned("b01");
    let id = p.arch.roofs[0].id.clone();
    assert_eq!(p.arch.roofs[0].kind, RoofKind::Shed);
    // The west side: the walls of the hall and of the bedroom.
    for id in [1, 2] {
        move_wall(&mut p, &WalId::new(id), -200).unwrap();
    }
    for id in [1, 2] {
        assert_eq!(wall_line(wall(&p, id)).unwrap().pos, 4400);
    }
    let roof = &p.arch.roofs[0];
    assert_eq!((roof.kind, &roof.id), (RoofKind::Gable, &id));
    assert_eq!((roof.slope_deg.0, roof.planes.len()), (25.0, 2));
    // Each of the two gables bends its wall once, and moves with the side; a wall that a
    // partition parts under the ridge rises to it instead.
    let bends = |p: &Project| -> usize { p.arch.walls.iter().map(|w| w.bends.len()).sum() };
    let ridge = roof.planes[0].points.iter().map(|q| q.2).max().unwrap();
    let base = p.levels[0].elevation_mm.0;
    let highest = p
        .arch
        .walls
        .iter()
        .filter(|w| w.most_height().0 + base == ridge.0);
    assert!(highest.count() >= 2 && bends(&p) <= 2);
    let planes = |p: &Project| (p.arch.roofs[0].kind, p.arch.roofs[0].planes.len());
    move_wall(&mut p, &WalId::new(1), 200).unwrap();
    let (kind, n) = planes(&p);
    assert!(kind == RoofKind::Gable && n > 2, "{n}");
    move_wall(&mut p, &WalId::new(1), -200).unwrap();
    assert_eq!(planes(&p), (RoofKind::Gable, 2));
    assert!(p.grid.iter().any(|g| g.pos_mm.0 == 4400));
    assert!(!p.grid.iter().any(|g| g.pos_mm.0 == 4600));
    assert_eq!(errors(&p), Vec::<Code>::new());
}

#[test]
fn a_wall_of_the_outline_moves_on_every_storey() {
    let mut p = planned("b02");
    let before = places(&p);
    // The west wall of the office on the ground floor; the bedroom over it has its west
    // side on the same stretch.
    move_wall(&mut p, &WalId::new(2), -300).unwrap();
    let side = |id: u64| {
        let s = p
            .arch
            .spaces
            .iter()
            .find(|s| s.id == SpcId::new(id))
            .unwrap();
        s.contour.iter().map(|v| v.0 .0).min().unwrap()
    };
    assert_eq!((side(3), side(6)), (11800, 11800));
    assert!(!plan_issues(&p)
        .0
        .iter()
        .any(|i| i.code == Code::PlanFootprintMismatch));
    let after = places(&p);
    for (id, (ax, pos, mid)) in &before {
        let (bx, bpos, bmid) = after[id];
        assert_eq!((ax, mid), (&bx, &bmid), "{id}");
        assert!(bpos == *pos || (*pos == 12100 && bpos == 11800), "{id}");
    }
}

#[test]
fn a_room_that_comes_to_the_stair_gets_a_wall() {
    let mut p = planned("b02");
    // The living room opens to the stair with no wall: the stair is open to the rooms
    // one passes through. The office takes its place and needs the wall.
    let walled = |p: &Project| {
        p.arch.walls.iter().any(|w| {
            wall_line(w).is_some_and(|l| {
                w.level.as_str() == "lvl-1"
                    && l.along_x
                    && l.pos == 21300
                    && l.lo <= 15700
                    && 18700 <= l.hi
            })
        })
    };
    assert!(!walled(&p));
    swap_rooms(&mut p, &SpcId::new(1), &SpcId::new(3)).unwrap();
    assert!(walled(&p));
    assert!(!errors(&p).contains(&Code::EnvelopeOpen));
}

#[test]
fn an_opening_no_wall_would_hold_refuses_the_edit() {
    let mut p = planned("b01");
    let was = p.clone();
    // The hall 1100 mm narrower from the west: its entrance would stick out past the
    // new corner.
    let e = move_wall(&mut p, &WalId::new(1), 1100).unwrap_err();
    assert_eq!(
        (e.path, e.reason, e.id.as_deref()),
        ("/offset_mm", "opening-in-the-way", Some("opn-6"))
    );
    let _ = was;
}
