// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan from a sketch on random sketches (`proptest`, 128 cases; `PROPTEST_CASES`
//! sets another number). A plan on a lattice (an outline cut into rooms of 2.7 to 5.4 m
//! on steps of 900 mm, so two different walls stand apart by more than twice the noise
//! and the distance that joins sides into one line; one or two storeys, a hall with a
//! stair through both) is drawn the way people draw: every side of every room off its
//! axis by up to 150 mm, each room on its own. For every sketch:
//!
//! - the plan is built (no refusal: no line spreads wider than two tolerances);
//! - no side moved farther than the tolerance of 200 mm, and every side that moved is in
//!   `changes`, with its room, its axis, where it was drawn and where it went;
//! - no overlap or gap of rooms, every wall on an axis of the grid, one outline, no span
//!   over the hard limit (H1, H7, H10, H12);
//! - the same sketch gives the same bytes.
//!
//! Then two sketches the plan refuses: a line spread over 600 mm (`sketch-shift-over`
//! with its ways out) and a slanted side (`reason: angle`); and a door drawn where a wall
//! ends at another goes into the wall along its line (PR 3.13).

use proptest::prelude::*;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use sikkatu_model::units::{Mm, Real};
use sikkatu_model::{
    AreaRange, Code, Fact, ProgramLevel, ProgramRoom, Project, RoomKind, Source, SpcId, Timestamp,
    Title, Uuid, Xy,
};
use sikkatu_plan::sketch::{from_sketch, Mark, OpeningIn, SketchFailure, SketchIn};

const TOL: i64 = 200;

/// A room on the lattice: storey (1, 2), x0, y0, x1, y1.
type Cell = (u8, i64, i64, i64, i64);

#[derive(Clone, Debug)]
struct Case {
    rooms: Vec<Cell>,
    /// The hall with the stair, on both storeys when there are two.
    stair: Option<(i64, i64, i64, i64)>,
    /// The offset of each side of each room: south, east, north, west.
    noise: Vec<[i64; 4]>,
}

/// The step of the cuts.
const STEP: i64 = 900;

/// Cuts `r` into rooms of 2700 to 5400 mm a side (within the soft span of the frame), on
/// steps of 900 mm, by the numbers of `cuts`.
fn cut(
    r: (i64, i64, i64, i64),
    cuts: &mut impl Iterator<Item = u32>,
    out: &mut Vec<(i64, i64, i64, i64)>,
) {
    let (x0, y0, x1, y1) = r;
    let (w, d) = (x1 - x0, y1 - y0);
    let c = cuts.next().unwrap_or(0);
    let along_x = w >= d;
    let span = if along_x { w } else { d };
    if span < 2 * 3 * STEP || (c.is_multiple_of(4) && span <= 6 * STEP) {
        out.push(r);
        return;
    }
    // A cut on the steps, each part at least three steps.
    let room = (span - 2 * 3 * STEP) / STEP;
    let at = 3 * STEP + i64::from(c % (room as u32 + 1)) * STEP;
    if along_x {
        cut((x0, y0, x0 + at, y1), cuts, out);
        cut((x0 + at, y0, x1, y1), cuts, out);
    } else {
        cut((x0, y0, x1, y0 + at), cuts, out);
        cut((x0, y0 + at, x1, y1), cuts, out);
    }
}

fn case() -> impl Strategy<Value = Case> {
    (
        1u8..=2,
        (7i64..=13, 7i64..=11),
        prop::collection::vec(any::<u32>(), 24),
        prop::collection::vec(prop::array::uniform4(-150i64..=150), 24),
    )
        .prop_map(|(levels, (w, d), cuts, noise)| {
            let (x0, y0) = (4000, 4000);
            let (x1, y1) = (x0 + w * STEP, y0 + d * STEP);
            let mut rooms: Vec<Cell> = Vec::new();
            let mut stair = None;
            // A hall of 2.7 m along the west side runs through both storeys.
            let hall = (x0, y0, x0 + 3 * STEP, y1);
            let rest = (x0 + 3 * STEP, y0, x1, y1);
            let mut it = cuts.into_iter();
            for storey in 1..=levels {
                let mut parts = Vec::new();
                if levels > 1 {
                    parts.push(hall);
                    cut(rest, &mut it, &mut parts);
                } else {
                    cut((x0, y0, x1, y1), &mut it, &mut parts);
                }
                rooms.extend(parts.into_iter().map(|(a, b, c, e)| (storey, a, b, c, e)));
            }
            if levels > 1 {
                stair = Some((x0 + 300, y0 + 1000, x0 + 2500, y0 + 4300));
            }
            let n = rooms.len();
            Case {
                rooms,
                stair,
                noise: noise.into_iter().cycle().take(n).collect(),
            }
        })
}

fn sketch(c: &Case) -> SketchIn {
    let rooms = c
        .rooms
        .iter()
        .zip(&c.noise)
        .enumerate()
        .map(|(i, (&(storey, x0, y0, x1, y1), n))| {
            let (x0, y0, x1, y1) = (x0 + n[3], y0 + n[0], x1 + n[1], y1 + n[2]);
            Mark {
                handle: format!("{:X}", 0x100 + i),
                storey,
                pts: vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
            }
        })
        .collect();
    let stairs = c
        .stair
        .iter()
        .map(|&(x0, y0, x1, y1)| Mark {
            handle: "FF".into(),
            storey: 1,
            pts: vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
        })
        .collect();
    SketchIn {
        rooms,
        stairs,
        openings: Vec::new(),
    }
}

fn project(s: &SketchIn) -> Project {
    let mut p = Project::new(
        Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        Title::parse("sketch").unwrap(),
        Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
    );
    let src = |h: &str| Source::Sketch {
        file: "inputs/sketch.dxf".into(),
        handle: h.into(),
    };
    p.site.boundary = Some(Fact::new(
        vec![
            Xy::new(0, 0),
            Xy::new(30000, 0),
            Xy::new(30000, 30000),
            Xy::new(0, 30000),
        ],
        src("1"),
    ));
    p.site.setbacks = Some(Fact::new(vec![Mm(2000); 4], src("1")));
    let levels = s.rooms.iter().map(|r| r.storey).max().unwrap_or(1);
    p.brief.levels_count = Some(Fact::new(levels, src("1")));
    for (i, m) in s.rooms.iter().enumerate() {
        let hall = m.pts[0].0 < 4300 && m.pts[1].0 < 7000 && levels > 1;
        p.brief.program.push(ProgramRoom {
            id: SpcId::new(i as u64 + 1),
            kind: if hall {
                RoomKind::Hall
            } else {
                RoomKind::Other
            },
            name: format!("Room {}", i + 1),
            level: ProgramLevel::Index(m.storey - 1),
            area_m2: Fact::new(
                AreaRange {
                    min: Real(1.0),
                    target: Real(10.0),
                    max: Real(200.0),
                },
                src(&m.handle),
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
    p
}

#[test]
fn a_sketch_within_the_tolerance_gives_its_plan() {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(128);
    let mut runner = TestRunner::new_with_rng(
        Config {
            cases,
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, &[37; 32]),
    );
    runner
        .run(&case(), |c| {
            let s = sketch(&c);
            let p = project(&s);
            let plan = match from_sketch(&p, &s, TOL) {
                Ok(plan) => plan,
                Err(e) => return Err(TestCaseError::fail(format!("refused: {e:?}"))),
            };
            let cand = &plan.candidate;
            // Each room by the axes, against its sides as drawn.
            for (i, m) in s.rooms.iter().enumerate() {
                let id = format!("spc-{}", i + 1);
                let sp = cand
                    .arch
                    .spaces
                    .iter()
                    .find(|x| x.id.as_str() == id)
                    .ok_or_else(|| TestCaseError::fail(format!("{id} not built")))?;
                let xs: Vec<i64> = sp.contour.iter().map(|v| v.0 .0).collect();
                let ys: Vec<i64> = sp.contour.iter().map(|v| v.1 .0).collect();
                let got = [
                    *ys.iter().min().unwrap(),
                    *xs.iter().max().unwrap(),
                    *ys.iter().max().unwrap(),
                    *xs.iter().min().unwrap(),
                ];
                let drawn = [m.pts[0].1, m.pts[1].0, m.pts[2].1, m.pts[0].0];
                for k in 0..4 {
                    let shift = got[k] - drawn[k];
                    prop_assert!(shift.abs() <= TOL, "{id}: {drawn:?} -> {got:?}");
                    if shift != 0 {
                        let axis = if k % 2 == 0 { "y" } else { "x" };
                        let listed = cand.changes.iter().any(|ch| {
                            ch.kind == "wall"
                                && ch.axis == Some(axis)
                                && ch.ids.contains(&id)
                                && ch.from_mm == Some(drawn[k])
                                && ch.to_mm == Some(got[k])
                        });
                        prop_assert!(
                            listed,
                            "{id}: side {k} {} -> {} not listed",
                            drawn[k],
                            got[k]
                        );
                    }
                }
            }
            for e in &plan.errors {
                prop_assert!(
                    !matches!(
                        e.code,
                        Code::PlanRoomOverlap
                            | Code::PlanGap
                            | Code::WallOffGrid
                            | Code::PlanFootprintMismatch
                            | Code::SpanOverLimit
                    ),
                    "{:?}",
                    e
                );
            }
            prop_assert!(plan.max_shift_mm <= TOL);
            // One sketch, one answer.
            let again =
                from_sketch(&p, &s, TOL).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            prop_assert_eq!(
                serde_json::to_string(&again.candidate).unwrap(),
                serde_json::to_string(cand).unwrap()
            );
            Ok(())
        })
        .unwrap();
}

/// Two rooms side by side, the wall between them drawn as given.
fn pair(east_of_a: i64, west_of_b: i64, slant: i64) -> SketchIn {
    SketchIn {
        rooms: vec![
            Mark {
                handle: "A1".into(),
                storey: 1,
                pts: vec![
                    (4000, 4000),
                    (east_of_a, 4000),
                    (east_of_a + slant, 8000),
                    (4000, 8000),
                ],
            },
            Mark {
                handle: "A2".into(),
                storey: 1,
                pts: vec![
                    (west_of_b, 4000),
                    (12000, 4000),
                    (12000, 8000),
                    (west_of_b, 8000),
                ],
            },
        ],
        ..SketchIn::default()
    }
}

#[test]
fn a_sketch_beyond_the_tolerance_is_refused_with_its_ways_out() {
    // Within: the wall between goes to the middle of the gap, on the lattice.
    let s = pair(7900, 8200, 0);
    let plan = from_sketch(&project(&s), &s, TOL).unwrap();
    let xs: Vec<i64> = plan.candidate.arch.spaces[0]
        .contour
        .iter()
        .map(|v| v.0 .0)
        .collect();
    assert!(xs.contains(&8100), "{xs:?}");
    assert!(plan
        .candidate
        .changes
        .iter()
        .any(|c| c.reason == "merge" && c.from_mm == Some(7900) && c.to_mm == Some(8100)));
    // Over: three sides 300 apart make one line 600 wide (the wall north of the first
    // two rooms runs on from theirs).
    let mut s = pair(7700, 8000, 0);
    s.rooms.push(Mark {
        handle: "A3".into(),
        storey: 1,
        pts: vec![(4000, 8000), (8300, 8000), (8300, 12000), (4000, 12000)],
    });
    s.rooms.push(Mark {
        handle: "A4".into(),
        storey: 1,
        pts: vec![(8300, 8000), (12000, 8000), (12000, 12000), (8300, 12000)],
    });
    match from_sketch(&project(&s), &s, TOL) {
        Err(SketchFailure::Refused(i)) => {
            assert_eq!(i.code, Code::SketchShiftOver);
            assert_eq!(i.data.as_ref().unwrap()["reason"], "line");
            assert_eq!(i.data.as_ref().unwrap()["need_mm"], 200);
            assert!(i.hint.contains("300"), "{}", i.hint);
        }
        other => panic!("{other:?}"),
    }
    // A larger tolerance takes it.
    assert!(from_sketch(&project(&s), &s, 300).is_ok());
    // A side slanted by 7 degrees.
    let s = pair(7900, 8100, 500);
    match from_sketch(&project(&s), &s, TOL) {
        Err(SketchFailure::Refused(i)) => {
            assert_eq!(i.data.as_ref().unwrap()["reason"], "angle");
            assert!(i.message.contains("7,1"), "{}", i.message);
        }
        other => panic!("{other:?}"),
    }
}

/// A door drawn 30 mm off the wall between the first two rooms and a third one, where the
/// wall between the first two ends: its middle lies on that wall, yet it goes into the
/// wall along its line (PR 3.13).
#[test]
fn a_door_at_a_junction_goes_into_the_wall_along_its_line() {
    let mut s = pair(8000, 8000, 0);
    s.rooms.push(Mark {
        handle: "A3".into(),
        storey: 1,
        pts: vec![(4000, 8000), (12000, 8000), (12000, 12000), (4000, 12000)],
    });
    s.openings.push(OpeningIn {
        handle: "D1".into(),
        storey: 1,
        door: true,
        a: (7550, 7970),
        b: (8450, 7970),
    });
    let plan = from_sketch(&project(&s), &s, TOL).unwrap();
    let ch = plan
        .candidate
        .changes
        .iter()
        .find(|c| c.handle.as_deref() == Some("D1"))
        .unwrap();
    // Along x on the wall y = 8000 between the first room and the third, moved off the
    // end of the wall between the first two.
    assert_eq!((ch.axis, ch.from_mm), (Some("x"), Some(8000)), "{ch:?}");
    assert!(ch.text.contains("Room 3"), "{}", ch.text);
}
