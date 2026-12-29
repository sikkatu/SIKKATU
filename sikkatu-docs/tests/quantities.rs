// SPDX-License-Identifier: AGPL-3.0-or-later
//! The quantities of the sample houses (PR 5.5): against a count by hand, against the concrete
//! counted another way, against each other, and as the files a release has.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_docs::quantities::bvbs::{self, check_sum};
use sikkatu_docs::quantities::cast::{Cast, Pour, Sort};
use sikkatu_docs::quantities::more::{asked, derived, Said, KNOWN};
use sikkatu_docs::quantities::rules::rules;
use sikkatu_docs::quantities::steel::Bars;
use sikkatu_docs::quantities::table::{Cell, Table};
use sikkatu_docs::quantities::words::words;
use sikkatu_docs::quantities::{all_words, house, xlsx, Bill, OF_BARS, TABLES};
use sikkatu_model::design::Design;
use sikkatu_model::lang::{with, Lang};
use sikkatu_model::rebar::Rebar;
use sikkatu_model::{from_json_str, Project};

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

fn read(path: &str) -> String {
    let path = tests_dir().join(path);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A sample house with the bars chosen for it.
struct House {
    project: Project,
    design: Design,
    rebar: Rebar,
}

impl House {
    fn of(name: &str) -> House {
        let of = |kind: &str| read(&format!("design/{name}.{kind}.json"));
        House {
            project: project(name),
            design: serde_json::from_str(&of("design")).unwrap(),
            rebar: serde_json::from_str(&of("rebar")).unwrap(),
        }
    }

    fn bill(&self) -> Bill<'_> {
        let bars = Bars {
            design: &self.design,
            rebar: &self.rebar,
        };
        Bill::new(&self.project, Some(bars), BTreeMap::new())
    }
}

fn project(name: &str) -> Project {
    from_json_str(&read(&format!("fixtures/{name}/project.json"))).unwrap()
}

const HOUSES: [&str; 2] = ["house-a", "house-b"];

/// Two houses with a terrace on the roof of each wing (PR 5.7): in Thailand, with the water going
/// out through the parapets, and under snow, insulated and with gullies.
const TERRACES: [&str; 2] = ["b33", "b32-snow"];

fn on_wings(name: &str) -> Project {
    from_json_str(&read(&format!("rafters/{name}.project.json"))).unwrap()
}

fn near(a: f64, b: f64, part: f64) -> bool {
    (a - b).abs() <= part * a.abs().max(b.abs())
}

/// The number of a cell; none where it is empty.
fn number(c: &Cell) -> Option<f64> {
    c.json().as_f64()
}

/// The numbers of a column of the rows whose cell `by` is `key`.
fn sum(t: &Table, by: &str, key: &str, column: &str) -> f64 {
    let at = |name: &str| t.columns.iter().position(|c| c.key == name).unwrap();
    let (by, column) = (at(by), at(column));
    let own = t.rows.iter().filter(|r| {
        let cell = r[by].json();
        cell.as_str()
            .map_or_else(|| cell.to_string(), str::to_string)
            == key
    });
    own.filter_map(|r| number(&r[column])).sum()
}

/// `house-a` against `tests/fixtures/house-a/expected/quantities.md`, a count by hand, within
/// 0.1 %: the concrete and the shuttering by pours and by parts, the steel by diameters, the
/// floors, walls, openings, piles and the roof.
#[test]
fn quantities_house_a() {
    let h = House::of("house-a");
    let b = h.bill();
    let t = |name: &str| b.table(name).unwrap_or_else(|| panic!("{name}"));
    let text = read("fixtures/house-a/expected/quantities.md");
    let table = text.split("## The table").nth(1).unwrap();
    let mut want: BTreeMap<&str, f64> = BTreeMap::new();
    for line in table.lines().filter(|l| l.starts_with("| ")) {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if let Ok(v) = cells[1].parse() {
            want.insert(cells[0], v);
        }
    }
    assert_eq!(want.len(), 42);

    let mut got: BTreeMap<String, f64> = BTreeMap::new();
    let (concrete, forms, pours) = (t("concrete"), t("formwork"), t("pours"));
    got.insert("concrete_m3".into(), concrete.total("volume_m3"));
    got.insert("forms_m2".into(), forms.total("area_m2"));
    got.insert("under_m2".into(), forms.total("under_m2"));
    got.insert("beside_m2".into(), forms.total("beside_m2"));
    got.insert("on_ground_m2".into(), pours.total("ground_m2"));
    for n in 1..=7 {
        let of = |column: &str| sum(&pours, "stage", &n.to_string(), column);
        got.insert(format!("pour_{n}_m3"), of("volume_m3"));
        got.insert(format!("pour_{n}_m2"), of("forms_m2"));
    }
    for kind in [
        "cap",
        "grade_beam",
        "ground",
        "column",
        "beam",
        "slab",
        "stair",
    ] {
        got.insert(
            format!("{kind}_m3"),
            sum(&concrete, "kind", kind, "volume_m3"),
        );
    }
    for d in [9, 10, 12] {
        let kg = sum(&t("rebar"), "dia_mm", &d.to_string(), "mass_kg");
        got.insert(format!("steel_{d}_kg"), kg);
    }
    for s in house::storeys(&h.project) {
        let id = s.level.id.as_str();
        got.insert(format!("{id}_outside_m2"), s.outside_m2);
        got.insert(format!("{id}_inside_m2"), s.inside_m2);
        got.insert(format!("{id}_rooms_m2"), s.rooms_m2());
    }
    for (key, ty) in [("wall_200_m2", "wtp-1"), ("wall_100_m2", "wtp-2")] {
        got.insert(key.into(), sum(&t("walls"), "type", ty, "net_m2"));
    }
    got.insert("openings".into(), t("openings").total("count"));
    got.insert("openings_m2".into(), t("openings").total("area_m2"));
    got.insert("piles".into(), t("piles").rows.len() as f64);
    got.insert("piles_m3".into(), t("piles").total("volume_m3"));
    got.insert("roof_m2".into(), t("roof").total("area_m2"));

    let names: BTreeSet<&str> = got.keys().map(String::as_str).collect();
    assert_eq!(names, want.keys().copied().collect());
    for (name, v) in &got {
        let hand = want[name.as_str()];
        assert!(near(*v, hand, 0.001), "{name}: {v}, by hand {hand}");
    }

    // What the manifest of a release says is the same.
    let s = b.summary();
    assert_eq!(s["concrete_m3"], 39.87);
    assert_eq!(s["concrete"][0]["class"], "B25");
    assert_eq!(
        (s["formwork_m2"].as_f64(), s["steel_kg"].as_f64()),
        (Some(300.52), Some(3173.5))
    );
    let steel: Vec<(i64, f64)> = s["steel"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| (q["d_mm"].as_i64().unwrap(), q["kg"].as_f64().unwrap()))
        .collect();
    assert_eq!(steel, [(9, 936.3), (10, 1286.1), (12, 951.1)]);
    assert_eq!(s["areas"][0]["gfa_m2"], 72.52);
}

/// The cubic metres of the parts are those of all of them together, measured another way (along
/// upright lines, `sikkatu_verify::quantities::poured`): nothing is counted twice, nothing is
/// left out.
#[test]
fn concrete_total_equals_union_volume() {
    let samples = HOUSES.map(|n| (n, project(n))).into_iter();
    for (name, p) in samples.chain(TERRACES.map(|n| (n, on_wings(n)))) {
        let own = Bill::new(&p, None, BTreeMap::new()).cast.mm3();
        let together = sikkatu_verify::quantities::poured(&p);
        assert!(near(own, together, 0.0005), "{name}: {own} {together}");
    }
}

/// A terrace of `b33` counted by hand. Its axes are 3.6 by 4.2 m apart; the wall of the house comes
/// 100 mm in, the parapets 20 mm: 3.48 by 4.16 m. The water goes to a spout in the parapet, 0.6 m
/// from its corner by the axes; the slab lies 170 mm under the storey, and the parapets, 120 mm
/// thick, go up to 1220 mm over it.
#[test]
fn a_terrace_by_hand() {
    let p = on_wings("b33");
    let b = Bill::new(&p, None, BTreeMap::new());
    let t = b.table("terraces").unwrap();
    let (floor, around) = (3.48 * 4.16, 2.0 * (3.48 + 4.16));
    // 30 mm at the spout and 2 % of the way from it, along x or along y, whichever is longer.
    let far = |i: i32, j: i32| {
        let (x, y) = (f64::from(i) * 0.02 + 0.03, f64::from(j) * 0.02 - 0.57);
        x.max(y.abs())
    };
    let all = (0..174).flat_map(|i| (0..208).map(move |j| (i, j)));
    let rise = 0.02 * all.map(|(i, j)| far(i, j)).sum::<f64>() / f64::from(174 * 208);
    let terrace = p.arch.spaces.iter().find(|s| s.open_sky.is_some()).unwrap();
    let own = t.rows.iter().filter(|r| r[0].json() == terrace.id.as_str());
    let own: Vec<&Vec<Cell>> = own.collect();
    // The cells have two digits after the point, those of the cubic metres three.
    let is = |row: usize, column: usize, want: f64, off: f64| {
        let has = number(&own[row][column]).unwrap();
        assert!((has - want).abs() <= off, "row {row}: {has} {want}");
    };
    let (area, volume, long, count) = (5, 6, 7, 8);
    // The screed; the waterproofing, 300 mm up over 60 mm of tiles and 10 of the mat; the mat; the
    // tiles; the bar over the waterproofing, the cap along the axes of the three parapets.
    is(0, area, floor, 0.0051);
    is(0, volume, floor * (0.03 + rise), 0.012);
    is(1, area, floor + around * 0.37, 0.0051);
    is(2, area, floor, 0.0051);
    is(3, area, floor, 0.0051);
    is(4, long, around, 0.0051);
    is(5, long, 2.0 * 3.6 + 4.2, 0.0051);
    // The spout, the overflow, the channel before a door 1.8 m wide.
    is(6, count, 1.0, 0.0);
    is(7, count, 1.0, 0.0);
    is(8, long, 1.8, 0.0051);
    assert_eq!(own.len(), 9);
    // Both of them together among what is bought: the screed by the cubic metre.
    let buy = b.table("buy").unwrap();
    let rows = buy.rows.iter().filter(|r| r[0].json() == "terrace");
    let rows: Vec<&Vec<Cell>> = rows.collect();
    assert_eq!(rows.len(), 9);
    let of = |t: &Table, r: usize, c: usize| number(&t.rows[r][c]).unwrap();
    let screed = of(&t, 0, volume) + of(&t, 9, volume);
    assert_eq!(rows[0][2].json(), "m3");
    assert!(near(number(&rows[0][3]).unwrap(), screed, 0.001));
    assert_eq!(rows[8][2].json(), "m");
}

/// The parapets of terraces are concrete of the frame, poured in one with the slab they stand on:
/// in no wall and in no floor. By hand for `b33`: 4.4 m along the end of each wing and 3.43 m from
/// it to the column on either side, 120 mm thick and 1390 high; forms at both faces, and where the
/// next columns will stand.
#[test]
fn parapets_are_poured_with_their_slabs() {
    let p = on_wings("b33");
    let b = Bill::new(&p, None, BTreeMap::new());
    let sum_of =
        |table: &str, column: &str| sum(&b.table(table).unwrap(), "kind", "parapet", column);
    let long = 4.4 + 2.0 * 3.43;
    let m3 = 2.0 * long * 0.12 * 1.39;
    let has = sum_of("concrete", "volume_m3");
    assert!((has - m3).abs() < 0.0006, "{has} {m3}");
    let round = (4.16 + 2.0 * 3.43) + (4.4 + 2.0 * 3.55);
    let m2 = 2.0 * round * 1.39 + 4.0 * 0.12 * 1.22;
    let has = sum_of("formwork", "area_m2");
    assert!((has - m2).abs() < 0.0051, "{has} {m2}");
    // With the beams and the slabs of the storey under them.
    let own = b.cast.bodies.iter().filter(|b| b.sort == Sort::Parapet);
    let slabs = b.cast.bodies.iter().filter(|b| b.sort == Sort::Slab);
    let pours: BTreeSet<Pour> = own.map(|b| b.pour).collect();
    let floors: BTreeSet<Pour> = slabs.map(|b| b.pour).collect();
    assert_eq!(pours, floors);
    let pours = b.table("pours").unwrap();
    let said = |r: &&Vec<Cell>| r[1].json() == "floor_parapets";
    assert_eq!(pours.rows.iter().filter(said).count(), 1);
    // As an element of IFC it is as high as from its slab to its top.
    let along = b.measures();
    let along = |name: &str| {
        let all = along["wal-27"].iter();
        all.filter(|m| m.name == name).map(|m| m.value).sum::<f64>()
    };
    assert!(near(along("Height"), 1.39, 1e-9));
    assert!(near(along("NetVolume"), 4.16 * 1.39 * 0.12, 1e-9));
    // The upper storey ends at the walls of its rooms, 8.4 by 12 m by the axes and 100 mm more on
    // every side.
    let upper = &house::storeys(&p)[1];
    assert!(near(upper.outside_m2, 8.6 * 12.2, 1e-6));
    let of_walls = house::covered_walls(&p);
    let guard = p
        .lib
        .wall_types
        .iter()
        .find(|t| t.core_out_mm.is_some())
        .unwrap();
    assert!(of_walls.iter().all(|c| c.ty.id != guard.id));
}

/// Where two parts of a small house stand in one place: a column keeps it before the beams, a
/// beam before the slab, whatever else is taken away; and what is taken away of one is there in
/// the other.
#[test]
fn a_place_has_one_owner() {
    let p = project("house-a");
    let of = |p: &Project, sort: Sort| -> f64 {
        let cast = Cast::new(p, 120.0);
        let own = cast.bodies.iter().filter(|b| b.sort == sort);
        own.map(|b| b.mm3).sum::<f64>() / 1e9
    };
    let mut bare = p.clone();
    bare.structure.columns.clear();
    // Without columns the beams go through: 12 joints of 0.3 by 0.2 at each of two decks less
    // what two beams share there.
    let grown = of(&bare, Sort::Beam) - of(&p, Sort::Beam);
    assert!(grown > 0.1 && grown < 0.648, "{grown}");
    assert_eq!(of(&bare, Sort::Column), 0.0);
    let mut flat = p.clone();
    flat.structure.beams.clear();
    // Without beams the slab goes over them: 0.12 of each, less the columns.
    let grown = of(&flat, Sort::Slab) - of(&p, Sort::Slab);
    assert!(
        near(grown, 0.12 * 0.1 * (30.6 + 2.0 * 21.9), 0.02),
        "{grown}"
    );
}

/// The schedules say the same: the pours sum up to the parts, the shuttering of both is one, every
/// bar is tied before one pour, and the bars of all schedules weigh as much.
#[test]
fn the_schedules_agree() {
    for name in HOUSES {
        let h = House::of(name);
        let b = h.bill();
        let t = |name: &str| b.table(name).unwrap_or_else(|| panic!("{name}"));
        let m3 = b.cast.mm3() / 1e9;
        for (table, column) in [("concrete", "volume_m3"), ("pours", "volume_m3")] {
            assert!(near(t(table).total(column), m3, 1e-9), "{name}: {table}");
        }
        assert!(
            near(t("rebar_steel").total("volume_m3"), m3, 1e-9),
            "{name}"
        );
        let forms = t("formwork").total("area_m2");
        assert!(near(forms, t("pours").total("forms_m2"), 1e-9), "{name}");
        let kg = h.rebar.summary.kg.0;
        for (table, column) in [
            ("rebar", "mass_kg"),
            ("rebar_pours", "mass_kg"),
            ("rebar_steel", "total_kg"),
            ("pours", "steel_kg"),
        ] {
            let own = t(table).total(column);
            assert!((own - kg).abs() < 1.0, "{name}: {table} {own} {kg}");
        }
        let mut tied: BTreeMap<u32, u32> = BTreeMap::new();
        for [pos, n] in b.before().into_iter().flatten() {
            *tied.entry(pos).or_default() += n;
        }
        let by_pours = t("rebar_pours");
        for p in &h.rebar.positions {
            assert_eq!(tied.get(&p.pos), Some(&p.n), "{name}: position {}", p.pos);
            let pos = p.pos.to_string();
            let n = sum(&by_pours, "pos", &pos, "count");
            assert_eq!(n, f64::from(p.n), "{name}: position {pos}");
        }
        // The bars of the columns stand before the foundation is poured, their stirrups over a
        // floor go round them before that storey is.
        let column = |stage: &str| {
            let own = |r: &&Vec<Cell>| r[0].json() == json!(stage.parse::<u32>().unwrap());
            let all = by_pours.rows.iter().filter(own);
            all.filter(|r| r[4].json() == "column").count()
        };
        assert!(column("1") > 0 && column("4") > 0, "{name}");
        // What is bought is no less than what is cut, and that no less than what is laid.
        let bought: f64 = t("order").total("mass_kg");
        assert!(bought > kg && bought < 1.25 * kg, "{name}: {bought} {kg}");
    }
}

/// The floor within the outer faces of a storey is no less than that within the inner ones, nor
/// that than its rooms; and the rooms by what they are for sum up to all of them.
#[test]
fn areas_invariants() {
    for name in HOUSES {
        let p = project(name);
        let storeys = house::storeys(&p);
        assert_eq!(storeys.len(), p.levels.len());
        for s in &storeys {
            let rooms = s.rooms_m2();
            assert!(s.outside_m2 >= s.inside_m2, "{name}");
            assert!(s.inside_m2 >= rooms && rooms > 0.5 * s.outside_m2, "{name}");
        }
        let b = Bill::new(&p, None, BTreeMap::new());
        let t = b.table("areas").unwrap();
        let by_use: f64 = ["living_m2", "service_m2", "circulation_m2", "other_m2"]
            .iter()
            .map(|c| t.total(c))
            .sum();
        assert!(near(by_use, t.total("nufa_m2"), 1e-9), "{name}");
        // A schedule of rooms names each once.
        assert_eq!(b.table("rooms").unwrap().rows.len(), p.arch.spaces.len());
    }
}

/// The concrete is poured from below upwards, and what stands in the ground first; the bars of a
/// column go in with the foundation it stands on.
#[test]
fn pours_follow_the_building() {
    let h = House::of("house-b");
    let b = h.bill();
    let mut all: Vec<Pour> = b.cast.bodies.iter().map(|b| b.pour).collect();
    all.sort();
    all.dedup();
    assert_eq!(all[0], Pour::Before);
    assert_eq!(all[1], Pour::Foundation);
    let t = b.table("pours").unwrap();
    let kinds: Vec<Value> = t.rows.iter().map(|r| r[1].json()).collect();
    assert!(kinds.contains(&"columns".into()) && kinds.contains(&"floor".into()));
    // Every pour is ordered with what stays in the pump, by the half of a cubic metre.
    let at = |name: &str| t.columns.iter().position(|c| c.key == name).unwrap();
    let (net, order) = (at("volume_m3"), at("order_m3"));
    for r in &t.rows {
        let (net, order) = (number(&r[net]).unwrap(), number(&r[order]).unwrap());
        assert!(
            order >= net * 1.05 - 1e-9 && order < net * 1.05 + 0.5,
            "{net} {order}"
        );
        assert_eq!((order * 2.0).fract(), 0.0);
    }
}

/// Every schedule, column and word has its words in every language, and no two columns of a
/// schedule are called alike.
#[test]
fn the_schedules_have_their_words() {
    let h = House::of("house-a");
    // The bars are those of another house: only the words count here.
    let wings = House {
        project: on_wings("b32-snow"),
        design: h.design.clone(),
        rebar: h.rebar.clone(),
    };
    let (b, on_wings) = (h.bill(), wings.bill());
    let known: BTreeSet<&str> = TABLES.into_iter().collect();
    assert!(OF_BARS.iter().all(|k| known.contains(k)));
    let same = |l: Lang| -> BTreeSet<String> {
        with(l, || {
            let mut own = b.tables();
            assert!(own.len() >= 15);
            own.extend(on_wings.tables());
            assert!(own.iter().any(|t| t.key == "terraces"));
            for t in &own {
                assert!(words().has_table(t.key), "{l:?}: {}", t.key);
                let heads: BTreeSet<String> = t.columns.iter().map(|c| c.head()).collect();
                assert_eq!(heads.len(), t.columns.len(), "{l:?}: {}", t.key);
                for c in &t.columns {
                    assert!(
                        c.name.is_some() || words().has_column(&c.key),
                        "{l:?}: {}",
                        c.key
                    );
                }
            }
            for (kind, key) in all_words(&own) {
                assert!(words().has(kind, &key), "{l:?}: {kind} {key}");
            }
            // The numbers the owner is asked for, and the steps they are for.
            for name in asked() {
                assert!(words().has("asks", &name), "{l:?}: {name}");
            }
            for s in &rules().steps {
                assert!(words().has("steps", &s.name), "{l:?}: {}", s.name);
                assert!(words().has("units", &s.unit), "{l:?}: {}", s.unit);
            }
            all_words(&own)
                .into_iter()
                .map(|(k, w)| format!("{k}/{w}"))
                .collect()
        })
    };
    let all: Vec<BTreeSet<String>> = Lang::ALL.into_iter().map(same).collect();
    assert!(all.iter().all(|w| w == &all[0]));
}

/// Stirrups of the steel and of the thickness of other bars: one column, one sum and one line to
/// buy, and the numbers of the bars that are cut go on.
#[test]
fn one_steel_is_counted_once() {
    let mut h = House::of("house-a");
    let before = h.bill().bars.unwrap().kg();
    let steel = &mut h.design.steel;
    steel.ties.class = steel.class.clone();
    steel.ties.grade = steel.grade.clone();
    let nets = h.design.plates[0].d_mm;
    let ties = h.rebar.positions.iter_mut().filter(|p| p.ties);
    ties.for_each(|p| p.d_mm = nets);
    let ties = h.rebar.cuts.iter_mut().filter(|c| c.ties);
    ties.for_each(|c| c.d_mm = nets);
    let b = h.bill();
    let bars = b.bars.unwrap();
    assert!(bars.kg() > before);

    for t in b.tables() {
        let keys: BTreeSet<&str> = t.columns.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys.len(), t.columns.len(), "{}", t.key);
    }
    let own = |t: &Table, r: &[Cell], keys: &[&str]| -> String {
        let at = |k: &&str| t.columns.iter().position(|c| c.key == **k).unwrap();
        let cells = keys.iter().map(|k| r[at(k)].json().to_string());
        cells.collect::<Vec<_>>().join(" ")
    };
    let once = |rows: &[Vec<Cell>], t: &Table, keys: &[&str]| {
        let all: BTreeSet<String> = rows.iter().map(|r| own(t, r, keys)).collect();
        assert_eq!(all.len(), rows.len(), "{}", t.key);
    };
    let t = b.table("order").unwrap();
    once(&t.rows, &t, &["dia_mm", "steel", "stock_mm"]);
    let t = b.table("buy").unwrap();
    once(&t.rows, &t, &["what", "size"]);
    let t = b.table("rebar").unwrap();
    once(&t.sums, &t, &["dia_mm", "steel"]);
    let t = b.table("cutlist").unwrap();
    once(&t.rows, &t, &["dia_mm", "bar_no"]);
    let t = b.table("rebar_steel").unwrap();
    let of = |c: &&sikkatu_docs::quantities::table::Column| c.key.contains("_d");
    let steels: Vec<&str> = t
        .columns
        .iter()
        .filter(of)
        .map(|c| c.key.as_str())
        .collect();
    let sum: f64 = steels.iter().map(|k| t.total(k)).sum();
    assert!(near(sum, bars.kg(), 0.001), "{sum} {}", bars.kg());
    let steel = b.summary()["steel"].as_array().unwrap().len();
    assert_eq!(steel, steels.len());
}

/// The workbook: a sheet for every schedule, the numbers of the CSV files in it, the same bytes
/// every time.
#[test]
fn the_workbook_has_the_schedules() {
    let h = House::of("house-a");
    let b = h.bill();
    let tables = b.tables();
    let book = xlsx::workbook(&tables).unwrap();
    assert_eq!(book, xlsx::workbook(&b.tables()).unwrap());
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&book[..])).unwrap();
    let mut file = |name: &str| {
        let mut text = String::new();
        let mut of = zip.by_name(name).unwrap_or_else(|e| panic!("{name}: {e}"));
        of.read_to_string(&mut text).unwrap();
        text
    };
    let index = file("xl/workbook.xml");
    assert_eq!(index.matches("<sheet ").count(), tables.len());
    for name in ["[Content_Types].xml", "_rels/.rels", "xl/styles.xml"] {
        assert!(file(name).starts_with("<?xml"), "{name}");
    }
    for (i, t) in tables.iter().enumerate() {
        let sheet = file(&format!("xl/worksheets/sheet{}.xml", i + 1));
        // Its name, what it is about and its head stand over it.
        let rows = 3 + t.rows.len() + t.sums.len();
        assert_eq!(sheet.matches("<row ").count(), rows, "{}", t.key);
        let cells = t.rows.iter().chain(&t.sums).flatten();
        let own = cells.filter(|c| number(c).is_some()).count();
        assert_eq!(sheet.matches("<v>").count(), own, "{}", t.key);
    }
}

/// A file for the machines that bend: a record of ASCII for every position, whose sum is right,
/// whose legs are the bar and close to a stirrup; read back they give the axis of the bar.
#[test]
fn bent_bars_read_back() {
    for name in HOUSES {
        let h = House::of(name);
        let b = h.bill();
        let text = bvbs::file(
            &b.bars.unwrap(),
            "House of @ \u{434}\u{43e}\u{43c}",
            "design-1",
        );
        assert!(text.is_ascii());
        let lines: Vec<&str> = text.split_terminator("\r\n").collect();
        assert_eq!(lines.len(), h.rebar.positions.len());
        for (line, p) in lines.iter().zip(&h.rebar.positions) {
            let at = line.rfind('C').unwrap() + 1;
            let sum: u32 = line[at..].trim_end_matches('@').parse().unwrap();
            assert_eq!(sum, check_sum(&line[..at]), "{line}");
            assert!(line.starts_with("BF2D@HjHouseof@rdesign-1@ia@p"), "{line}");
            let field = |name: char| {
                let of = line.split('@').find(|f| f.starts_with(name)).unwrap();
                of[1..].to_string()
            };
            assert_eq!(
                (field('p'), field('n')),
                (p.pos.to_string(), p.n.to_string())
            );
            assert_eq!(field('d'), p.d_mm.to_string());

            // The legs over the outer faces, taken back to the axis with sharp corners.
            let legs = bvbs::legs(p);
            assert_eq!(legs.len(), p.axis_mm.len() - 1, "{line}");
            let half = p.d_mm as f64 / 2.0;
            let round = p.mandrel_mm.map_or(0.0, |m| m.0 / 2.0) + half;
            let past = |w: f64| {
                let w = w.to_radians().abs();
                let t = libm::tan(w / 2.0);
                match w <= std::f64::consts::FRAC_PI_2 + 1e-6 {
                    true => t * half,
                    false => round + half - round * t,
                }
            };
            for (i, (long, _)) in legs.iter().enumerate() {
                let [a, c] = [&p.axis_mm[i], &p.axis_mm[i + 1]];
                let [x, y] = [a[0].0 - c[0].0, a[1].0 - c[1].0];
                let axis = (x * x + y * y).sqrt();
                let before = i.checked_sub(1).map_or(0.0, |i| past(legs[i].1));
                let after = if i + 1 < legs.len() {
                    past(legs[i].1)
                } else {
                    0.0
                };
                assert!((axis + before + after - long).abs() < 1e-6, "{line}");
            }
            // The last leg turns nowhere.
            assert!(line.contains("@w0@C"), "{line}");
        }
    }
}

/// Chairs hold the upper nets up: enough of them for the slabs, cut of what is left of the bars
/// as far as that goes, the rest of bars that are bought for them.
#[test]
fn chairs_come_of_offcuts() {
    let h = House::of("house-b");
    let bars = h.bill().bars.unwrap();
    let chairs = bars.chairs(&h.project);
    // Under the raft and under the slabs. By hand, of the bars of 10 to 16 mm: pieces of 0.98 m
    // give 1140 x 16, 1490, 1700 x 8, 1040 x 22, 1050 x 20 and 1390 x 10 one each, 1980 x 8 and
    // 2740 x 5 two, 3250 x 11 three, 5340 five; of 0.51 m then 550 x 7, 600 x 4, 640, 700 x 22,
    // 800 x 27 and 850 x 35 one each.
    let of: Vec<(i64, u32, u32)> = chairs
        .iter()
        .map(|c| (c.length_mm, c.n, c.of_offcuts))
        .collect();
    assert_eq!(of, [(980, 228, 141), (510, 484, 96)]);
    // The others are cut of bars of 12 m that are bought for them: 87 by twelve, 388 by 23.
    let buys = bars.buys(&h.project);
    let of: Vec<(i64, i64, u32)> = buys
        .iter()
        .filter(|b| b.chairs > 0)
        .map(|b| (b.d_mm, b.stock_mm, b.chairs))
        .collect();
    assert_eq!(of, [(10, 12_000, 8 + 17)]);
    assert!(buys.iter().all(|b| b.order() > b.cut + b.chairs));
}

/// What follows from numbers of the owner: nothing without them, and each step names those that
/// are missing, not the steps it goes on from; with them, by hand.
#[test]
fn more_by_the_numbers_of_the_owner() {
    let p = project("house-a");
    let b = Bill::new(&p, None, BTreeMap::new());
    assert!(b.table("more").is_none());
    let own = asked();
    assert!(own.iter().all(|n| !KNOWN.contains(&n.as_str())));
    for d in b.derived() {
        let lacks = d.value.unwrap_err();
        let known = |n: &String| own.contains(n) || n == "steel_kg";
        assert!(
            !lacks.is_empty() && lacks.iter().all(known),
            "{}: {lacks:?}",
            d.name
        );
    }
    let one = |v: f64| Said {
        v,
        source: "site".into(),
    };
    let said = [
        ("blinding_m", 0.1),
        ("dig_side_m", 0.3),
        ("swell_part", 0.25),
    ];
    let said: BTreeMap<String, Said> = said.map(|(k, v)| (k.to_string(), one(v))).into();
    let found: BTreeMap<String, f64> = derived(&b, &said)
        .into_iter()
        .filter_map(|d| Some((d.name, d.value.ok()?.0)))
        .collect();
    // The caps and the grade beams lie on 7.716 + 10.207 m2.
    assert!(near(found["blinding_m3"], 1.7923, 1e-3), "{found:?}");
    // Caps of 9.1195 m2, 43.46 m round: 0.3 wider at each side, and a square at each corner.
    let pits = 9.1195 + (8.0 * 3.2 + 3.0 * 4.42 + 4.6) * 0.3 + 4.0 * 12.0 * 0.09;
    assert!(near(found["pits_m2"], pits, 1e-3), "{found:?} {pits}");
    assert!(near(found["trenches_m2"], 52.5 * 0.85, 1e-3), "{found:?}");
    let away = found["soil_away_m3"] / 1.25;
    let back = found["dig_m3"] - away;
    assert!(near(found["backfill_m3"], back, 1e-9), "{found:?}");
    assert!(!found.contains_key("bed_m3"), "{found:?}");
    let t = Bill::new(&p, None, said).table("more").unwrap();
    assert_eq!(t.rows.len(), found.len());
}
