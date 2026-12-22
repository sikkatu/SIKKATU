// SPDX-License-Identifier: AGPL-3.0-or-later
//! Every local edit of nine plans (PR 3.14): b01-b06 as the generator made them (variant
//! c1 of `tests/plans/`) and p01-p03 as `plan.from_sketch` makes them from their
//! sketches. Each wall moved by 100 to 600 mm either way, each rectangular room 100, 300
//! and 600 mm wider, narrower, deeper and shallower, each two rooms swapped; then:
//!
//! - no door or window moves in the world: an edit that is made keeps every opening on
//!   its line at the same place, and one on the stretch that moved moves across with it;
//! - an edit that is made leaves no error that only a broken model or plan has: an open
//!   outline, a wall off the grid, an opening out of its wall, on another opening or
//!   unlike its type, a gap or an overlap of rooms, storeys with different outlines, a
//!   missing wall between rooms, a wall off the height of its storey, an area unlike the
//!   contour, a roof off the house, a door into the void; what is left are the rules of
//!   a plan the edit may break (area, width, daylight, the way in, the stair, the
//!   distance of an opening to a node), and the operation rolls such an edit back;
//! - the walls of the outline move: more than a third of their moves are made, on every
//!   storey of the house at once.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{
    content_hash, from_json_str, validate, Code, Material, OpeningType, Origin, Project, Severity,
    SpcId, Timestamp, Title, Uuid, WallType,
};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply};
use sikkatu_plan::edit::{move_wall, resize_room, swap_rooms};
use sikkatu_verify::layout::wall_line;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn agent() -> Env<'static> {
    let mut e = Env::new(Actor::Agent, Channel::Cli);
    e.clock = || Timestamp::parse("2026-03-01T00:00:00Z").unwrap();
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000001").map_err(|e| e.to_string());
    e
}

fn run(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.llm = Some("off".into());
    dispatch(&c, &agent())
}

/// Every element with an origin, as `plan.apply` and the edits leave them.
fn stamp(p: &mut Project, seq: u64) {
    let o = || Some(Origin::new(seq, "test"));
    macro_rules! set {
        ($list:expr) => {
            for x in $list.iter_mut().filter(|x| x.origin.is_none()) {
                x.origin = o();
            }
        };
    }
    set!(p.levels);
    set!(p.grid);
    set!(p.lib.materials);
    set!(p.lib.wall_types);
    set!(p.lib.opening_types);
    set!(p.arch.spaces);
    set!(p.arch.walls);
    set!(p.arch.openings);
    set!(p.arch.stairs);
    set!(p.arch.roofs);
}

/// Variant c1 of `tests/plans/<name>.seed1.json` in the project of its brief, as
/// `plan.apply` writes it: counters above every number, origins on every element.
fn generated(name: &str) -> Project {
    let read = |path: String| -> Value {
        serde_json::from_str(&fs::read_to_string(repo().join(path)).unwrap()).unwrap()
    };
    let b = read(format!("tests/briefs/{name}.brief.json"));
    let g = read(format!("tests/plans/{name}.seed1.json"));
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
    let next = |ns: Vec<u64>| ns.into_iter().max().unwrap_or(0) + 1;
    let counters = [
        (
            "lvl",
            next(p.levels.iter().map(|x| x.id.number()).collect()),
        ),
        ("grd", next(p.grid.iter().map(|x| x.id.number()).collect())),
        (
            "spc",
            next(p.arch.spaces.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "wal",
            next(p.arch.walls.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "opn",
            next(p.arch.openings.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "str",
            next(p.arch.stairs.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "rof",
            next(p.arch.roofs.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "mat",
            next(p.lib.materials.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "wtp",
            next(p.lib.wall_types.iter().map(|x| x.id.number()).collect()),
        ),
        (
            "otp",
            next(p.lib.opening_types.iter().map(|x| x.id.number()).collect()),
        ),
    ];
    for (prefix, n) in counters {
        p.meta.next_id.insert(prefix.to_string(), n);
    }
    p.normalize();
    stamp(&mut p, 1);
    p
}

/// The plan `plan.from_sketch` makes of `tests/sketch/<name>.dxf`, applied.
fn sketched(name: &str, dir: &Path) -> Project {
    assert!(run("project.new", json!({"title": name}), dir).ok);
    fs::create_dir_all(dir.join("inputs")).unwrap();
    fs::copy(
        repo().join(format!("tests/sketch/{name}.dxf")),
        dir.join("inputs/sketch.dxf"),
    )
    .unwrap();
    assert!(run("sketch.read", json!({"file": "inputs/sketch.dxf"}), dir).ok);
    let hash = run("brief.summary", json!({}), dir).result.unwrap()["summary_hash"].clone();
    let r = run(
        "brief.confirm",
        json!({"summary_hash": hash, "owner_reply": "yes"}),
        dir,
    );
    assert!(r.ok, "{}", r.to_json());
    let r = run("plan.from_sketch", json!({}), dir);
    assert!(r.ok, "{}", r.to_json());
    let id = r.result.unwrap()["run"].as_str().unwrap().to_string();
    let r = run("plan.apply", json!({"run": id, "candidate": "c1"}), dir);
    assert!(r.ok, "{}", r.to_json());
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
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

/// The errors of the model and of the plan with their elements.
fn errors(p: &Project) -> BTreeSet<(Code, Vec<String>)> {
    validate(p)
        .into_iter()
        .chain(sikkatu_verify::plan_issues(p).0)
        .filter(|i| i.severity == Severity::Error)
        .map(|i| (i.code, i.ids.clone()))
        .collect()
}

/// Errors only a broken model or plan has.
const BROKEN: [Code; 21] = [
    Code::SchemaInvalid,
    Code::RefMissing,
    Code::IdDuplicate,
    Code::OriginMissing,
    Code::ContourOpen,
    Code::ContourSelfIntersect,
    Code::OpeningOutsideWall,
    Code::OpeningOverlap,
    Code::OpeningTypeMismatch,
    Code::RoofPlanePoint,
    Code::EnvelopeOpen,
    Code::PlanRoomOverlap,
    Code::PlanGap,
    Code::WallOffGrid,
    Code::PlanFootprintMismatch,
    Code::SpanOverLimit,
    Code::WallMissing,
    Code::WallHeightMismatch,
    Code::RoomAreaMismatch,
    Code::RoofMisplaced,
    Code::DoorToVoid,
];

/// What an edit that is made leaves: the codes of the errors it adds.
fn fresh(before: &BTreeSet<(Code, Vec<String>)>, after: &Project) -> BTreeSet<Code> {
    errors(after)
        .into_iter()
        .filter(|e| !before.contains(e))
        .map(|e| e.0)
        .collect()
}

/// What became of an edit: refused with its reason, made, or rolled back by the checks;
/// an edit that breaks the model or the plan fails the test.
fn judge(
    name: &str,
    what: &str,
    before: &BTreeSet<(Code, Vec<String>)>,
    q: Result<Project, String>,
) -> String {
    match q {
        Err(reason) => format!("refused {reason}"),
        Ok(mut q) => {
            stamp(&mut q, 2);
            let added = fresh(before, &q);
            let broken: Vec<&Code> = added.iter().filter(|c| BROKEN.contains(c)).collect();
            assert!(broken.is_empty(), "{name} {what}: {broken:?}");
            if added.is_empty() {
                "made".to_string()
            } else {
                "rolled back".to_string()
            }
        }
    }
}

#[test]
fn every_edit_keeps_the_openings_and_the_plan_whole() {
    let d = tempfile::tempdir().unwrap();
    let mut plans: Vec<(String, Project)> = ["b01", "b02", "b03", "b04", "b05", "b06"]
        .iter()
        .map(|n| (n.to_string(), generated(n)))
        .collect();
    for n in ["p01", "p02", "p03"] {
        plans.push((n.to_string(), sketched(n, &d.path().join(n))));
    }
    let mut tally: BTreeMap<&str, BTreeMap<String, usize>> = BTreeMap::new();
    let (mut outline_moves, mut outline_made) = (0, 0);
    for (name, p) in &plans {
        let before = errors(p);
        assert!(
            !before.iter().any(|e| BROKEN.contains(&e.0)),
            "{name}: {before:?}"
        );
        let at = places(p);
        for w in &p.arch.walls {
            let l = wall_line(w).unwrap();
            let outline = w.external;
            for off in [
                -600, -500, -400, -300, -200, -100, 100, 200, 300, 400, 500, 600,
            ] {
                let mut q = p.clone();
                let r = move_wall(&mut q, &w.id, off);
                if r.is_ok() {
                    // No opening moves but across with the stretch it stands on.
                    for (id, (ax, pos, mid)) in &places(&q) {
                        let (bx, bpos, bmid) = at[id];
                        assert_eq!((*ax, *mid), (bx, bmid), "{name} {} {off}: {id}", w.id);
                        assert!(
                            *pos == bpos
                                || (bx == l.along_x && bpos == l.pos && *pos == l.pos + off),
                            "{name} {} {off}: {id}",
                            w.id
                        );
                    }
                }
                let key = judge(
                    name,
                    &format!("{} {off}", w.id),
                    &before,
                    r.map(|_| q).map_err(|e| e.reason.to_string()),
                );
                if outline {
                    outline_moves += 1;
                    outline_made += usize::from(key == "made");
                }
                *tally.entry("move").or_default().entry(key).or_default() += 1;
            }
        }
        for s in p.arch.spaces.iter().filter(|s| s.contour.len() == 4) {
            let xs: Vec<i64> = s.contour.iter().map(|v| v.0 .0).collect();
            let ys: Vec<i64> = s.contour.iter().map(|v| v.1 .0).collect();
            let w0 = xs.iter().max().unwrap() - xs.iter().min().unwrap();
            let d0 = ys.iter().max().unwrap() - ys.iter().min().unwrap();
            for d in [-600, -300, -100, 100, 300, 600] {
                for (w, dd) in [(Some(w0 + d), None), (None, Some(d0 + d))] {
                    let mut q = p.clone();
                    let r = resize_room(&mut q, &s.id, w, dd);
                    if r.is_ok() {
                        for (id, (ax, _, mid)) in &places(&q) {
                            assert_eq!((*ax, *mid), (at[id].0, at[id].2), "{name} {}: {id}", s.id);
                        }
                    }
                    let key = judge(
                        name,
                        &format!("{} {w:?} {dd:?}", s.id),
                        &before,
                        r.map(|_| q).map_err(|e| e.reason.to_string()),
                    );
                    *tally.entry("resize").or_default().entry(key).or_default() += 1;
                }
            }
        }
        let ids: Vec<SpcId> = p.arch.spaces.iter().map(|s| s.id.clone()).collect();
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                let mut q = p.clone();
                let r = swap_rooms(&mut q, a, b);
                let key = judge(
                    name,
                    &format!("{a} {b}"),
                    &before,
                    r.map(|_| q).map_err(|e| e.reason.to_string()),
                );
                *tally.entry("swap").or_default().entry(key).or_default() += 1;
            }
        }
    }
    eprintln!("{tally:#?}\noutline moves made: {outline_made} of {outline_moves}");
    assert!(
        3 * outline_made > outline_moves,
        "{outline_made} of {outline_moves}"
    );
    let moves: usize = tally["move"].values().sum();
    assert!(moves > 2000, "{moves}");
}
