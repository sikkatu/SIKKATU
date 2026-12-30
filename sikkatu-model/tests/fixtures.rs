// SPDX-License-Identifier: AGPL-3.0-or-later
//! Acceptance of the model on the samples in `tests/fixtures/`: each loads and saves
//! byte for byte, `empty` is what the constructor makes, the samples have no findings,
//! every `bad/<code>.patch.json` applied to `house-a` gives exactly its own code, and
//! `house-a` and `house-b` have the shape their descriptions ask for.
//!
//! `SIKKATU_MODEL_WRITE=1 cargo test -p sikkatu-model --test fixtures` rewrites `empty`
//! and the canonical form of the samples (after a change of the schema).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde_json::Value;
use sikkatu_model::*;

const SAMPLES: [&str; 3] = ["empty", "house-a", "house-b"];

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures")
}

fn read(rel: &str) -> String {
    let p = fixtures().join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn write_mode() -> bool {
    std::env::var("SIKKATU_MODEL_WRITE").as_deref() == Ok("1")
}

fn load(name: &str) -> Project {
    from_json_str(&read(&format!("{name}/project.json")))
        .unwrap_or_else(|i| panic!("{name}: {} {:?}", i.message, i.data))
}

fn empty_project() -> Project {
    Project::new(
        Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        Title::parse("empty").unwrap(),
        Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
    )
}

#[test]
fn empty_is_what_the_constructor_makes() {
    let made = empty_project().to_canonical_json().unwrap();
    let path = fixtures().join("empty/project.json");
    if write_mode() {
        std::fs::write(&path, &made).unwrap();
    }
    assert_eq!(read("empty/project.json"), made);
    let ops = std::fs::read(fixtures().join("empty/ops.jsonl")).unwrap();
    assert!(ops.is_empty(), "the journal of empty is empty");
}

#[test]
fn samples_round_trip_byte_for_byte() {
    for name in SAMPLES {
        let rel = format!("{name}/project.json");
        let text = read(&rel);
        let out = load(name).to_canonical_json().unwrap();
        if write_mode() && out != text {
            std::fs::write(fixtures().join(&rel), &out).unwrap();
            continue;
        }
        assert!(out == text, "{rel} is not in canonical form");
        assert!(!text.starts_with('\u{feff}') && !text.contains('\r') && text.ends_with("}\n"));
    }
}

#[test]
fn samples_have_no_findings() {
    for name in SAMPLES {
        let issues = validate(&load(name));
        assert!(issues.is_empty(), "{name}: {issues:#?}");
    }
}

#[test]
fn bad_fixtures() {
    let base: Value = serde_json::from_str(&read("house-a/project.json")).unwrap();
    // Directories are spoiled releases (`<code>/out/`), `<code>.loads.patch.json` are patches to
    // the loads of the house, `<code>.results.patch.json` to an analysis, `<code>.second.json` what stands beside one, `<code>.vendor.patch.json`
    // patches to the data of a maker and `<code>.terrace.patch.json` to a house with terraces;
    // sikkatu-verify checks them.
    let of_a_run = |p: &PathBuf| {
        let name = p.to_string_lossy();
        let of_runs = [
            ".loads", ".results", ".modal", ".design", ".rebar", ".rafters", ".vendor", ".terrace",
            ".cooling", ".vrf",
        ];
        let of_runs = of_runs.map(|e| format!("{e}.patch.json"));
        of_runs.iter().any(|e| name.ends_with(e)) || name.ends_with(".second.json")
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(fixtures().join("bad"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file() && !of_a_run(p))
        .collect();
    files.sort();
    let mut seen = BTreeSet::new();
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let code_name = name
            .strip_suffix(".patch.json")
            .unwrap_or_else(|| panic!("{name}: not <code>.patch.json"));
        // The longest code the name starts with: a code may have a second sample.
        let code = Code::ALL
            .iter()
            .copied()
            .filter(|c| code_name.starts_with(c.as_str()))
            .max_by_key(|c| c.as_str().len())
            .unwrap_or_else(|| panic!("{name}: unknown code"));
        let patch: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        let mut doc = base.clone();
        patch::apply_patch(&mut doc, &patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let text = serde_json::to_string_pretty(&doc).unwrap();
        let mut issues = validate_text(&text);
        // A sample of the plan is a valid model whose plan is wrong: the check `plan` of
        // sikkatu-verify finds it (its test of the samples); the model has nothing. So it is
        // with one the analysis cannot take (`norm-data`, PR 4.1), with a frame that does not
        // hold or has no report to stand on (PR 4.2) and with building services designed for
        // another house (PR 8.2).
        if matches!(
            code.group(),
            Group::Plan
                | Group::Warnings
                | Group::Staleness
                | Group::MepStaleness
                | Group::Analysis
                | Group::FrameAndPiles
        ) || code == Code::GeologyMissing
        {
            assert!(issues.is_empty(), "{name}: {issues:#?}");
            seen.insert(code);
            continue;
        }
        // A sample of the inputs is a valid model whose inputs are wrong.
        if issues.is_empty() {
            let model = sikkatu_model::from_json_str(&text).unwrap();
            issues = sikkatu_model::input::input_issues(&model);
        }
        let codes: BTreeSet<Code> = issues.iter().map(|i| i.code).collect();
        assert_eq!(codes, BTreeSet::from([code]), "{name}: {issues:#?}");
        for i in &issues {
            assert!(
                !i.message.contains('{') && !i.hint.contains('{'),
                "{name}: placeholder left in {:?} / {:?}",
                i.message,
                i.hint
            );
        }
        seen.insert(code);
    }
    for c in Code::ALL.iter().filter(|c| c.group() == Group::Model) {
        assert!(seen.contains(c), "no tests/fixtures/bad/{c}.patch.json");
    }
}

// ------------------------------------------------------------------ shapes

fn bbox(points: impl Iterator<Item = Xy>) -> (i64, i64, i64, i64) {
    let mut b = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for p in points {
        b = (
            b.0.min(p.0 .0),
            b.1.min(p.1 .0),
            b.2.max(p.0 .0),
            b.3.max(p.1 .0),
        );
    }
    b
}

/// Does the wall run along a side of the contour (collinear and overlapping)?
fn wall_on_contour(w: &Wall, contour: &[Xy]) -> bool {
    let n = contour.len();
    (0..n).any(|i| {
        let (p, q) = (contour[i], contour[(i + 1) % n]);
        let (a, b) = (w.a, w.b);
        let along_x = p.1 == q.1 && a.1 == b.1 && a.1 == p.1;
        let along_y = p.0 == q.0 && a.0 == b.0 && a.0 == p.0;
        let overlap = |s: (i64, i64), t: (i64, i64)| {
            s.0.max(s.1).min(t.0.max(t.1)) > s.0.min(s.1).max(t.0.min(t.1))
        };
        (along_x && overlap((p.0 .0, q.0 .0), (a.0 .0, b.0 .0)))
            || (along_y && overlap((p.1 .0, q.1 .0), (a.1 .0, b.1 .0)))
    })
}

fn overlaps(a: &[Xy], b: &[Xy]) -> bool {
    let pa = units::poly(a);
    let pb = units::poly(b);
    sikkatu_geom::intersection(&pa, &pb).unwrap().area() > 0
}

/// The common rules of both houses; returns the count of spaces.
fn common_shape(p: &Project) -> usize {
    // Two storeys, the first at 0.000, storey heights 3000 to 3200.
    assert_eq!(p.levels.len(), 2);
    let mut lv = p.levels.clone();
    lv.sort_by_key(|l| l.elevation_mm);
    assert_eq!(lv[0].elevation_mm, Mm(0));
    for l in &lv {
        assert!((3000..=3200).contains(&l.height_mm.0), "{}", l.id);
    }
    // Every habitable room has a window in an external wall on its contour.
    let walls: BTreeMap<&str, &Wall> = p.arch.walls.iter().map(|w| (w.id.as_str(), w)).collect();
    for s in p.arch.spaces.iter().filter(|s| s.kind.habitable()) {
        let lit = p.arch.openings.iter().any(|o| {
            let w = walls[o.host.as_str()];
            o.kind == OpeningKind::Window
                && w.external
                && w.level == s.level
                && wall_on_contour(w, &s.contour)
        });
        assert!(lit, "{} has no window", s.id);
    }
    assert!(p.arch.spaces.iter().any(|s| s.kind == RoomKind::Bathroom));
    assert!(!p.arch.stairs.is_empty());
    // Wet rooms of the upper storey stand over wet rooms of the lower one.
    let (lo, hi) = (&lv[0].id, &lv[1].id);
    for s in p
        .arch
        .spaces
        .iter()
        .filter(|s| &s.level == hi && matches!(s.kind, RoomKind::Bathroom | RoomKind::Toilet))
    {
        let stacked = p
            .arch
            .spaces
            .iter()
            .any(|t| &t.level == lo && t.kind.wet() && overlaps(&s.contour, &t.contour));
        assert!(stacked, "{} is not over a wet room", s.id);
    }
    // v1: every wall is infill of the frame.
    assert!(p.arch.walls.iter().all(|w| !w.load_bearing));
    // Windows of two types and doors of two types.
    let types = |k: OpeningKind| -> (usize, BTreeSet<&str>) {
        let v: Vec<&Opening> = p.arch.openings.iter().filter(|o| o.kind == k).collect();
        (v.len(), v.iter().map(|o| o.opening_type.as_str()).collect())
    };
    let (windows, wt) = types(OpeningKind::Window);
    let (doors, dt) = types(OpeningKind::Door);
    assert!(
        windows >= 6 && wt.len() >= 2,
        "{windows} windows of {} types",
        wt.len()
    );
    assert!(
        doors >= 3 && dt.len() >= 2,
        "{doors} doors of {} types",
        dt.len()
    );
    // Grid: at least three axes each way, steps up to 4500 mm, spans up to 6000 mm.
    for dir in [GridDir::X, GridDir::Y] {
        let mut pos: Vec<i64> = p
            .grid
            .iter()
            .filter(|g| g.dir == dir)
            .map(|g| g.pos_mm.0)
            .collect();
        pos.sort();
        assert!(pos.len() >= 3, "{dir:?}: {} axes", pos.len());
        assert!(
            pos.windows(2).all(|w| w[1] - w[0] <= 4500),
            "{dir:?}: step over 4500"
        );
    }
    let axis: BTreeMap<&str, i64> = p.grid.iter().map(|g| (g.id.as_str(), g.pos_mm.0)).collect();
    for b in &p.structure.beams {
        let (ax, ay, bx, by) = (
            axis[b.a.x.as_str()],
            axis[b.a.y.as_str()],
            axis[b.b.x.as_str()],
            axis[b.b.y.as_str()],
        );
        let span = (bx - ax).abs().max((by - ay).abs());
        assert!(span <= 6000, "{} spans {span}", b.id);
    }
    // Every column stands on a node and every pile is square.
    let secs: BTreeMap<&str, &Section> =
        p.lib.sections.iter().map(|s| (s.id.as_str(), s)).collect();
    for pl in &p.structure.piles {
        let s = secs[pl.section.as_str()];
        assert_eq!(s.b_mm, s.h_mm, "{}", pl.id);
    }
    // Boreholes with SPT by depth and a water level.
    assert_eq!(p.geology.boreholes.len(), 3);
    for b in &p.geology.boreholes {
        assert!(
            b.gwt_depth_mm.is_some() && b.samples.iter().filter(|s| s.n.is_some()).count() >= 3,
            "{}",
            b.id
        );
    }
    p.arch.spaces.len()
}

#[test]
fn house_a_shape() {
    let p = load("house-a");
    let spaces = common_shape(&p);
    assert!((6..=10).contains(&spaces), "{spaces} spaces");
    // A rectangle without a notch, at most 10 x 8 m: every end of an external wall lies on
    // the bounding box of the external walls.
    let ext: Vec<&Wall> = p.arch.walls.iter().filter(|w| w.external).collect();
    let (x0, y0, x1, y1) = bbox(ext.iter().flat_map(|w| [w.a, w.b]));
    assert!(
        x1 - x0 <= 10_000 && y1 - y0 <= 8_000,
        "{} x {}",
        x1 - x0,
        y1 - y0
    );
    for w in &ext {
        for e in [w.a, w.b] {
            assert!(
                e.0 .0 == x0 || e.0 .0 == x1 || e.1 .0 == y0 || e.1 .0 == y1,
                "{} is inside the box",
                w.id
            );
        }
    }
    assert!(p.arch.roofs.iter().all(|r| r.kind == RoofKind::Shed));
    // Separate pile caps on at least three different pile counts, and grade beams.
    let st = &p.structure;
    let counts: BTreeSet<usize> = st
        .footings
        .iter()
        .filter(|f| f.kind == FootingKind::PileCap)
        .map(|f| f.piles.len())
        .collect();
    assert!(
        counts.iter().all(|n| (1..=4).contains(n)) && counts.len() >= 3,
        "{counts:?}"
    );
    assert!(st.footings.iter().any(|f| f.kind == FootingKind::GradeBeam));
    assert!(st.footings.iter().all(|f| f.kind != FootingKind::Raft));
    let fc = st.foundation_choice.as_ref().unwrap();
    assert_eq!((fc.kind, fc.rule), (FoundationKind::PileCaps, 5));
}

#[test]
fn house_b_shape() {
    let p = load("house-b");
    let spaces = common_shape(&p);
    assert!(spaces >= 12, "{spaces} spaces");
    // An L: the external walls of a storey enclose less than their bounding box.
    let lvl1 = &p.levels.iter().min_by_key(|l| l.elevation_mm).unwrap().id;
    let ext: Vec<&Wall> = p
        .arch
        .walls
        .iter()
        .filter(|w| w.external && &w.level == lvl1)
        .collect();
    let (x0, _y0, x1, y1) = bbox(ext.iter().flat_map(|w| [w.a, w.b]));
    let corners: BTreeSet<(i64, i64)> = ext
        .iter()
        .flat_map(|w| [w.a, w.b])
        .map(|q| (q.0 .0, q.1 .0))
        .collect();
    assert!(
        !corners.contains(&(x1, y1)) || !corners.contains(&(x0, y1)),
        "not an L"
    );
    assert!(p.arch.roofs.iter().all(|r| r.kind == RoofKind::Gable));
    let st = &p.structure;
    assert_eq!(
        st.footings
            .iter()
            .filter(|f| f.kind == FootingKind::Raft)
            .count(),
        1
    );
    let fc = st.foundation_choice.as_ref().unwrap();
    assert_eq!((fc.kind, fc.rule), (FoundationKind::Raft, 2));
    // The top metre of the boreholes is loose fill (N below 4).
    for b in &p.geology.boreholes {
        assert!(
            b.samples
                .iter()
                .any(|s| s.to_mm.0 <= 1000 && s.n.is_some_and(|n| n < 4)),
            "{}",
            b.id
        );
    }
}

/// A place of the plan by the labels of the axes: a side belongs to the axis beside it, or
/// to the next one outward.
#[test]
fn places_by_the_axes() {
    let mut p = load("house-a");
    for (g, label) in p.grid.iter_mut().zip(["1", "2", "3", "4", "A", "B", "C"]) {
        g.label = label.to_string();
    }
    let at = |dir: GridDir| -> Vec<i64> {
        let of = p.grid.iter().filter(|g| g.dir == dir);
        of.map(|g| g.pos_mm.0).collect()
    };
    let (x, y) = (at(GridDir::X), at(GridDir::Y));
    assert_eq!((x.len(), y.len()), (4, 3));
    let over = |lo, hi| p.axes_over(lo, hi).unwrap();
    assert_eq!(over([x[1], y[2]], [x[1], y[2]]), "2/C");
    assert_eq!(over([x[0], y[1]], [x[2], y[1]]), "1\u{2013}3/B");
    assert_eq!(
        over([x[0] - 150, y[0] - 1500], [x[3] + 150, y[1] + 400]),
        "1\u{2013}4/A\u{2013}B"
    );
    let middle = (x[1] + x[2]) / 2;
    assert_eq!(over([middle, y[0]], [middle, y[0]]), "2\u{2013}3/A");
    let node = |x: usize, y: usize| Node {
        x: p.grid[x].id.clone(),
        y: p.grid[4 + y].id.clone(),
    };
    assert_eq!(p.axes_at(&node(3, 0)), "4/A");
    assert_eq!(p.axes_from(&node(2, 1), &node(0, 1)), "1\u{2013}3/B");
    p.grid.clear();
    assert_eq!(p.axes_over([0, 0], [1, 1]), None);
}

/// Where the middle of a load is, by hand: a floor with the opening of a stair, a wall that is
/// heavier at one end, a post; one along a column is on the axis of its column.
#[test]
fn the_middle_of_a_load() {
    let load = |v: serde_json::Value| -> sikkatu_model::Load { serde_json::from_value(v).unwrap() };
    let near = |l: &sikkatu_model::Load, want: [f64; 2]| {
        let got = l.middle().unwrap();
        assert!((got[0] - want[0]).abs() < 1e-9, "{got:?} {want:?}");
        assert!((got[1] - want[1]).abs() < 1e-9, "{got:?} {want:?}");
    };
    // 6 x 4 m less 2 x 1 m at its upper right corner, whichever way round they go.
    let floor = |hole: serde_json::Value| {
        load(serde_json::json!({
            "kind": "area", "on": "slb-1", "what": "floor", "kpa": 1.0,
            "contour": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "holes": [hole],
        }))
    };
    let want = [
        (24.0 * 3000.0 - 2.0 * 5000.0) / 22.0,
        (24.0 * 2000.0 - 2.0 * 3500.0) / 22.0,
    ];
    near(
        &floor(serde_json::json!([
            [4000, 3000],
            [6000, 3000],
            [6000, 4000],
            [4000, 4000]
        ])),
        want,
    );
    near(
        &floor(serde_json::json!([
            [4000, 4000],
            [6000, 4000],
            [6000, 3000],
            [4000, 3000]
        ])),
        want,
    );
    let line = |kn_m: [f64; 2]| {
        load(serde_json::json!({
            "kind": "line", "on": "bem-1", "what": "wall",
            "a": [1000, 500], "b": [4000, 500], "kn_m": kn_m,
        }))
    };
    near(&line([2.0, 2.0]), [2500.0, 500.0]);
    near(&line([0.0, 3.0]), [3000.0, 500.0]);
    let post = serde_json::json!({
        "kind": "point", "on": "bem-1", "what": "roof", "at": [700, 800], "kn": 5.0,
    });
    near(&load(post), [700.0, 800.0]);
    let own = serde_json::json!({
        "kind": "height", "on": "col-1", "what": "frame", "z_mm": [0, 3000], "kn_m": 2.2,
    });
    assert_eq!(load(own).middle(), None);
}
