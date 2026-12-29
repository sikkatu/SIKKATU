// SPDX-License-Identifier: AGPL-3.0-or-later
//! The drawings of a house (PR 6.4): the sizes of a small one added up by hand, the points another
//! program reckoned, and whether the sheets of houses of every shape can be read, in five languages.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use sikkatu_docs::arch::{papers, points};
use sikkatu_docs::legible::{census, faults, struck, texts};
use sikkatu_docs::on_screen::Sheet;
use sikkatu_model::lang::{with, Lang};
use sikkatu_model::terrace::parapet_of;
use sikkatu_model::walls::{LayerOf, WallLayer};
use sikkatu_model::{from_json_str, Mm, OpeningKind, Project};

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

fn read(path: &str) -> String {
    let path = tests_dir().join(path);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn project(path: &str) -> Project {
    from_json_str(&read(path)).unwrap_or_else(|i| panic!("{path}: {}", i.message))
}

/// The two samples, two houses on wings with terraces, one of them under snow, the small one, one
/// with little room for its words, and one with little room for its bars.
const HOUSES: [&str; 7] = [
    "fixtures/house-a/project.json",
    "fixtures/house-b/project.json",
    "rafters/b33.project.json",
    "rafters/b32-snow.project.json",
    "drawing/dim01.project.json",
    NARROW,
    "crowded/k03.json",
];
const NARROW: &str = "drawing/narrow/project.json";

fn drawn(p: &Project) -> Vec<(String, Vec<u8>)> {
    papers(p, &|id| id.to_string()).unwrap()
}

/// The sheet of those with the number `number`.
fn sheet<'a>(all: &'a [(String, Vec<u8>)], number: &str) -> &'a [u8] {
    let own = all.iter().find(|(name, _)| name.starts_with(number));
    &own.unwrap_or_else(|| panic!("no {number}")).1
}

/// A dimension: what it says, and whether it goes along x.
fn sizes(dxf: &[u8]) -> Vec<(i64, bool, f64)> {
    let text = String::from_utf8_lossy(dxf);
    let mut lines = text.lines();
    let mut all: Vec<BTreeMap<i32, f64>> = Vec::new();
    let mut on = false;
    while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
        let code: i32 = code.trim().parse().unwrap();
        if code == 0 {
            on = value == "DIMENSION";
            if on {
                all.push(BTreeMap::new());
            }
        } else if let (true, Ok(v)) = (on, value.trim().parse::<f64>()) {
            all.last_mut().unwrap().entry(code).or_insert(v);
        }
    }
    let one = |g: BTreeMap<i32, f64>| {
        let along = g.get(&50).copied().unwrap_or(0.0) == 0.0;
        // Where its line stands across.
        (
            g[&42].round() as i64,
            along,
            g[if along { &20 } else { &10 }],
        )
    };
    all.into_iter().map(one).collect()
}

/// The sizes of the plan of `tests/drawing/dim01.project.json` added up by hand
/// (`tests/drawing/SOURCE.md`): below and on the left three rows, the openings with the walls that
/// end there, the axes, the whole; inside, the rooms from wall to wall and the door between them.
#[test]
fn a_small_house_has_the_sizes_added_up_by_hand() {
    let p = project("drawing/dim01.project.json");
    let all = drawn(&p);
    let mut rows: BTreeMap<(bool, i64), Vec<i64>> = BTreeMap::new();
    for (v, along, at) in sizes(sheet(&all, "A-01")) {
        rows.entry((along, at.round() as i64)).or_default().push(v);
    }
    let of = |along: bool| -> Vec<Vec<i64>> {
        let own = rows.iter().filter(|(k, _)| k.0 == along);
        own.map(|(_, v)| v.clone()).collect()
    };
    // From below upwards.
    assert_eq!(
        of(true),
        [
            vec![8200],
            vec![4000, 4000],
            vec![100, 1500, 1200, 1300, 1000, 1000, 2000, 100],
            vec![3850, 3850],
        ]
    );
    // From the left to the right.
    assert_eq!(
        of(false),
        [
            vec![6200],
            vec![6000],
            vec![100, 2500, 1500, 2000, 100],
            vec![5800],
            vec![1900, 900, 3000],
        ]
    );
    let said = with(Lang::Ru, || texts(sheet(&drawn(&p), "A-01")));
    let has = |t: &str| said.iter().any(|s| s == t);
    assert!(has("22,33") && has("44,66") && has("1200\u{d7}1200") && has("900\u{d7}2100"));
}

/// `setout.csv` of `house-a` as another program reckoned it from the same model
/// (`tests/fixtures/house-a/expected/SOURCE.md`): whole millimetres, so the very same.
#[test]
fn setout_house_a() {
    let p = project("fixtures/house-a/project.json");
    let csv = with(Lang::Ru, || points(&p, None).csv());
    assert!(csv.starts_with('\u{feff}') && csv.ends_with("\r\n"));
    let own: Vec<&str> = csv.trim_start_matches('\u{feff}').lines().collect();
    let want = read("fixtures/house-a/expected/setout.csv");
    let want: Vec<&str> = want.trim_start_matches('\u{feff}').lines().collect();
    assert_eq!(own, want);
    // The marks of the piles and of the columns come with the design.
    let design = serde_json::from_str(&read("design/house-a.design.json")).unwrap();
    let csv = with(Lang::En, || points(&p, Some(&design)).csv());
    let row = |id: &str| {
        csv.lines()
            .find(|l| l.starts_with(&format!("{id},")))
            .unwrap()
    };
    assert!(
        row("pil-1").starts_with("pil-1,pile,PILE,3000,3650,-1050,"),
        "{}",
        row("pil-1")
    );
    let mark = |id: &str| row(id).rsplit(',').next().unwrap().to_string();
    assert!(
        !mark("pil-1").is_empty() && mark("col-1").ends_with(" 1/\u{410}"),
        "{}",
        mark("col-1")
    );
}

/// Every sheet of every house can be read: no word on another or on a line, nothing beyond the
/// frame, every size true; and there are the sheets there have to be.
#[test]
fn the_sheets_of_every_house_can_be_read() {
    for path in HOUSES {
        let p = project(path);
        // All languages on the first one, on the others one after another.
        let n = HOUSES.iter().position(|h| *h == path).unwrap();
        let own = match n {
            0 => Lang::ALL.to_vec(),
            _ => vec![Lang::ALL[n % Lang::ALL.len()], Lang::Ru],
        };
        for lang in own {
            let sheets = with(lang, || drawn(&p));
            let mut numbers: Vec<&str> = Vec::new();
            for (name, dxf) in &sheets {
                let wrong: Vec<String> = faults(dxf).into_iter().chain(struck(dxf)).collect();
                assert_eq!(wrong, Vec::<String>::new(), "{path} {} {name}", lang.tag());
                numbers.push(name.split('_').next().unwrap());
            }
            let has = |n: &str| numbers.contains(&n);
            assert!(
                ["A-01", "A-20", "A-30", "A-40"].into_iter().all(has),
                "{path}: {numbers:?}"
            );
            assert_eq!(has("A-02"), p.levels.len() > 1, "{path}");
            assert_eq!(has("A-10"), !p.arch.roofs.is_empty(), "{path}");
            // One is of the axes, and one of the plot where there is one.
            let last = if p.site.boundary.is_some() {
                "A-51"
            } else {
                "A-50"
            };
            assert_eq!(numbers.last(), Some(&last), "{path}");
        }
    }
}

/// A plan whose words have no room on the first paper goes on a larger one at a larger scale; its
/// other sheets stay as they are.
#[test]
fn a_crowded_plan_gets_a_larger_paper() {
    let all = drawn(&project(NARROW));
    let on = |number: &str| {
        let text = String::from_utf8_lossy(sheet(&all, number));
        let sheet = Sheet::read(&text).unwrap();
        (sheet.format().to_string(), sheet.paper().1)
    };
    assert_eq!(on("A-01"), ("A2".to_string(), 75.0));
    assert_eq!(on("A-10"), ("A3".to_string(), 100.0));
}

/// A landing that lies on the wall behind it has a niche there: the plan has its size, how high it
/// begins and in what order the wall is laid. One in front of a thinner wall ends at that.
#[test]
fn a_landing_in_a_wall_has_its_niche() {
    let said = |p: &Project| with(Lang::En, || texts(sheet(&drawn(p), "A-01")));
    let mut p = project("fixtures/house-b/project.json");
    let has = |all: &[String], t: &str| all.iter().any(|s| s == t);
    // 9 of 18 risers of 3100 up, a slab of 200 under it.
    let all = said(&p);
    let size = "2100\u{a0}\u{d7}\u{a0}100\u{a0}\u{d7}\u{a0}200";
    for t in ["niche", size, "+1.550", "+1.350"] {
        assert!(has(&all, t), "{t}: {all:?}");
    }
    p.lib.wall_types[0].thickness_mm = Mm(140);
    let all = said(&p);
    assert!(has(&all, "+1.550") && !has(&all, "niche") && !has(&all, "+1.350"));
}

/// The top of the parapet of a terrace is told where one sees it: on the sides and on a section.
#[test]
fn the_top_of_a_parapet_is_told() {
    let p = project("rafters/b33.project.json");
    let own = p.arch.walls.iter().find(|w| parapet_of(&p, w).is_some());
    let wall = own.unwrap();
    let level = p.levels.iter().find(|l| l.id == wall.level).unwrap();
    let top = level.elevation_mm.0 + wall.height_mm.0;
    let told = format!("+{}.{:03}", top / 1000, top % 1000);
    let sheets = with(Lang::En, || drawn(&p));
    let has = |of: &str| {
        let mut own = sheets.iter().filter(|(name, _)| name.starts_with(of));
        own.any(|(_, dxf)| texts(dxf).contains(&told))
    };
    assert!(has("A-2") && has("A-3"), "{told}");
}

/// Two times the same house, the same bytes.
#[test]
fn a_house_is_drawn_the_same_every_time() {
    let p = project(HOUSES[2]);
    assert!(drawn(&p) == drawn(&p));
}

/// `house-a` with outside walls of layers.
fn layered() -> Project {
    let mut p = project(HOUSES[0]);
    let t = &mut p.lib.wall_types[0];
    let layer = |of: LayerOf, mm: i64| WallLayer {
        of,
        material: (of != LayerOf::Air).then(|| t.material.clone()),
        thickness_mm: Mm(mm),
        stands: of == LayerOf::Facing,
    };
    let all = [
        (LayerOf::Insulation, 100),
        (LayerOf::Air, 40),
        (LayerOf::Facing, 120),
    ];
    t.outside = all.map(|(of, mm)| layer(of, mm)).to_vec();
    p
}

/// A layer that is on no sheet is of no use, and one that `data/layers.json` has not has no colour:
/// all of them are used, by the drawings of a house or of the frame of its roof.
#[test]
fn every_layer_is_on_some_sheet() {
    let mut used: BTreeSet<String> = BTreeSet::new();
    for p in HOUSES.map(project).into_iter().chain([layered()]) {
        for (name, dxf) in drawn(&p) {
            assert_eq!(
                faults(&dxf),
                Vec::<String>::new(),
                "{} {name}",
                p.meta.title
            );
            used.extend(census(&dxf).layers.into_keys());
        }
    }
    for name in ["house-a.timber", "house-a.steel", "b32-snow"] {
        let frame = serde_json::from_str(&read(&format!("rafters/{name}.json"))).unwrap();
        let p = match name {
            "b32-snow" => project("rafters/b32-snow.project.json"),
            _ => project("fixtures/house-a/project.json"),
        };
        for (_, dxf) in sikkatu_docs::rafters::papers(&p, &frame).unwrap() {
            used.extend(census(&dxf).layers.into_keys());
        }
    }
    let file = fs::read_to_string(tests_dir().join("../data/layers.json")).unwrap();
    let file: serde_json::Value = serde_json::from_str(&file).unwrap();
    let all = file["layers"].as_array().unwrap().iter();
    let all: BTreeSet<String> = all
        .map(|l| l["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(used, all);
}

/// The mark of a window stays when another one has gone, and one that comes gets the next number.
#[test]
fn a_mark_stays_when_another_window_goes() {
    let mut p = project("drawing/dim01.project.json");
    p.number_openings();
    let mark = |p: &Project, id: &str| {
        let own = p.lib.opening_types.iter().find(|t| t.id.as_str() == id);
        own.and_then(|t| t.mark)
    };
    // Doors and windows are counted each by themselves.
    let all = ["otp-1", "otp-2", "otp-3", "otp-4"];
    assert_eq!(
        all.map(|id| mark(&p, id)),
        [Some(1), Some(1), Some(2), Some(2)]
    );
    let marks = |p: &Project| {
        let said = with(Lang::En, || texts(sheet(&drawn(p), "A-01")));
        let own = said
            .into_iter()
            .filter(|t| t.starts_with("W-") || t.starts_with("D-"));
        own.collect::<BTreeSet<String>>()
    };
    let of = |all: &[&str]| {
        all.iter()
            .map(|m| m.to_string())
            .collect::<BTreeSet<String>>()
    };
    assert_eq!(marks(&p), of(&["D-1", "D-2", "W-1", "W-2"]));
    p.arch
        .openings
        .retain(|o| o.opening_type.as_str() != "otp-1");
    let mut wider = p.lib.opening_types.remove(0);
    wider.id = sikkatu_model::OtpId::new(5);
    (wider.width_mm, wider.mark) = (Mm(1800), None);
    let mut o = p.arch.openings[1].clone();
    o.id = sikkatu_model::OpnId::new(5);
    (o.host, o.offset_mm) = (p.arch.walls[2].id.clone(), Mm(1000));
    (o.width_mm, o.opening_type) = (Mm(1800), wider.id.clone());
    assert_eq!(o.kind, OpeningKind::Window);
    p.lib.opening_types.push(wider);
    p.arch.openings.push(o);
    p.number_openings();
    assert_eq!(marks(&p), of(&["D-1", "D-2", "W-2", "W-3"]));
}
