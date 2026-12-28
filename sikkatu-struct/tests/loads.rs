// SPDX-License-Identifier: AGPL-3.0-or-later
//! `loads.build` on the sample houses (PR 4.3): the loads of `house-a` against numbers
//! worked out apart from the program, what each case is made of, snow, other walls, the
//! way down to the piles, and why there may be no loads.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde_json::Value;
use sikkatu_model::loads_file::{LoadsFile, ModelFile, BASE, ROOF};
use sikkatu_model::{
    from_json_str, validate, BeamKind, ColId, Fact, Lang, Load, LoadPer, LoadWhat, Loads, Masonry,
    Mm, Project, Real, RoofKind, RoomKind, Snow, Source, Xy,
};
use sikkatu_struct::{
    build_loads, build_walls, loads_file, walls_unsaid, way_down, LoadsReport, NoLoads,
};

fn fixture(rel: &str) -> String {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
    std::fs::read_to_string(dir.join(rel)).unwrap()
}

fn house(name: &str) -> Project {
    from_json_str(&fixture(&format!("{name}/project.json"))).unwrap()
}

fn loads(p: &Project) -> (Loads, LoadsReport) {
    build_loads(p, 7).unwrap()
}

/// The sums by what the loads are, kN.
fn by_what(l: &Loads, case: usize) -> BTreeMap<LoadWhat, f64> {
    let mut out = BTreeMap::new();
    for x in &l.cases[case].loads {
        *out.entry(x.what()).or_default() += x.kn();
    }
    out
}

fn snow(kpa: f64) -> Option<Fact<Snow>> {
    let source = Source::Assumption {
        reason: "test".into(),
    };
    let value = Snow {
        ground_kpa: Real(kpa),
        region: None,
    };
    Some(Fact::new(value, source))
}

/// The loads of `house-a` within a thousandth of `expected/loads.json`, which a script
/// apart from the program worked out: every part of the frame and every wall as a box,
/// their union cut at the faces of the boxes.
#[test]
fn house_a_weighs_what_was_worked_out_by_hand() {
    let want: Value = serde_json::from_str(&fixture("house-a/expected/loads.json")).unwrap();
    let kn = |key: &str| want[key].as_f64().unwrap();
    let p = house("house-a");
    let (l, report) = loads(&p);
    let near = |name: &str, got: f64, want: f64| {
        assert!(
            (got - want).abs() <= want * 0.001,
            "{name}: {got} for {want}"
        );
    };
    let sums: Vec<_> = (0..5).map(|i| by_what(&l, i)).collect();
    near("frame", sums[0][&LoadWhat::Frame], kn("frame"));
    assert!((report.concrete_m3 - kn("concrete_m3")).abs() <= 0.051);
    near("floor", sums[1][&LoadWhat::Floor], kn("floor"));
    near("ceiling", sums[1][&LoadWhat::Ceiling], kn("ceiling"));
    near("walls", sums[1][&LoadWhat::Wall], kn("walls_with_doors"));
    near("soil", sums[1][&LoadWhat::Soil], kn("soil"));
    // Half of the lower flight stands on the ground: no grade beam lies near its foot.
    let stair = sums[1][&LoadWhat::Stair] + report.ground_kn;
    assert!((stair - kn("stair")).abs() < 0.06, "stair: {stair}");
    near("roof", sums[2][&LoadWhat::Roof], kn("roof"));
    let (on_floors, on_stair) = (kn("people_on_floors"), kn("people_on_stair"));
    // But for those on the same half of a flight: 0.9 x 2.0 m under 3 kPa.
    let people = on_floors + on_stair - 0.9 * 2.0 * 3.0 / 2.0;
    near("people", sums[3][&LoadWhat::People], people);
    near("repair", sums[4][&LoadWhat::Repair], kn("repair"));
    let house: f64 = (0..3).flat_map(|i| sums[i].values()).sum();
    near("house", l.house_t.unwrap().0, house / 9.81);

    // Single loads: the roof on the beams across its slope, the concrete of beams.
    let line = |what: LoadWhat, a: (i64, i64), b: (i64, i64), frame: &str| {
        let ends = [Xy::new(a.0, a.1), Xy::new(b.0, b.1)];
        let all = l.cases.iter().flat_map(|c| &c.loads);
        let found = all.filter(|x| x.what() == what && x.on().starts_with(frame));
        let of = |x: &Load| match x {
            Load::Line { a, b, kn_m, .. } if [*a, *b] == ends => Some(kn_m[0].0),
            _ => None,
        };
        let v: Vec<f64> = found.filter_map(of).collect();
        assert!(!v.is_empty(), "{what:?} {ends:?}");
        v[0]
    };
    let by_hand = |key: &str, got: f64| {
        let want = want["kn_m"][key].as_f64().unwrap();
        assert!((got - want).abs() < 0.0015, "{key}: {got} for {want}");
    };
    let roof = |y: i64| line(LoadWhat::Roof, (3000, y), (6000, y), "bem");
    by_hand("roof_beam_at_4000", roof(4000));
    by_hand("roof_beam_at_7600", roof(7600));
    // From face to face of the columns.
    let own = |y: i64, frame| line(LoadWhat::Frame, (3150, y), (5850, y), frame);
    by_hand("floor_beam_inside", own(7600, "bem"));
    by_hand("floor_beam_at_the_edge", own(4000, "bem"));
    by_hand("grade_beam", own(4000, "ftg"));
}

/// What stands in the model: five cases with their totals, factors and the numbers they are
/// made with, each with its source; the model holds.
#[test]
fn the_cases_say_what_they_are_made_of() {
    for name in ["house-a", "house-b"] {
        let mut p = house(name);
        let (l, _) = loads(&p);
        let ids: Vec<&str> = l.cases.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["lc-1", "lc-2", "lc-3", "lc-4", "lc-5"], "{name}");
        for c in &l.cases {
            let sum: f64 = c.loads.iter().map(Load::kn).sum();
            assert!((c.total_kn.0 - sum).abs() <= 0.051, "{name} {}", c.id);
            assert!((c.total_t.0 - sum / 9.81).abs() <= 0.051, "{name} {}", c.id);
            assert!(
                !c.name.is_empty() && !c.values.is_empty(),
                "{name} {}",
                c.id
            );
            for v in &c.values {
                assert!(!v.text.is_empty() && !v.source.is_empty(), "{name}: {v:?}");
                assert!(!v.text.contains(['{', '}']), "{name}: {v:?}");
                assert!(v.value.0 > 0.0, "{name}: {v:?}");
            }
            // Every kind of load of the case has a number.
            for x in &c.loads {
                assert!(c.values.iter().any(|v| v.what == x.what()), "{name}: {x:?}");
            }
        }
        let house: f64 = l.cases[..3].iter().map(|c| c.total_t.0).sum();
        assert!((l.house_t.unwrap().0 - house).abs() < 0.2, "{name}");
        p.loads = l;
        p.meta.next_id.insert("lc".into(), 6);
        assert_eq!(validate(&p), [], "{name}");
    }
}

/// The words of the cases are in the language of the project, their sources too: a Russian
/// norm goes by its number in Latin letters elsewhere.
#[test]
fn the_words_of_the_loads_in_each_language() {
    let mut p = house("house-a");
    p.site.snow = snow(1.5);
    let cyrillic = |s: &str| s.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
    for l in Lang::ALL {
        let cases = sikkatu_model::lang::with(l, || loads(&p).0.cases);
        let mut said: Vec<String> = Vec::new();
        for c in cases {
            said.extend([c.name, c.source.clone()]);
            said.extend(c.values.into_iter().flat_map(|v| [v.text, v.source]));
            assert!(c.source.contains("20.13330.2016, "), "{l:?}: {}", c.source);
        }
        for s in &said {
            assert!(!s.is_empty(), "{l:?}");
            assert!(l == Lang::Ru || !cyrillic(s), "{l:?}: {s}");
        }
        let people = if l == Lang::Ru {
            "8.3"
        } else {
            "SP 20.13330.2016, 8.2.1"
        };
        assert!(said.iter().any(|s| s.contains(people)), "{l:?}: {said:?}");
    }
    // The blocks of the sample have a density of their own; those of the catalogue weigh
    // with their plaster, and the words say so.
    let plaster = |p: &Project| {
        let of = sikkatu_model::lang::with(Lang::En, || loads(p).0.cases[1].values.clone());
        of.iter().any(|v| v.text.ends_with("with its plaster"))
    };
    assert!(!plaster(&p));
    build_walls(&mut p, Masonry::Aac, 1);
    assert!(plaster(&p));
}

/// The file for a program that draws, with ids in place of `GlobalId`s.
fn file(p: &Project) -> LoadsFile {
    let of = ModelFile {
        file: "model.ifc".into(),
        sha256: sikkatu_model::sha256_hex(b"model"),
    };
    loads_file(p, of, &str::to_string, None).unwrap()
}

/// Every load and every part of the frame says where in the house it is: the storey whose
/// floor it is, the roof or the foundation, and between which axes.
#[test]
fn the_file_says_where_in_the_house_it_is() {
    for name in ["house-a", "house-b"] {
        let mut p = house(name);
        p.loads = loads(&p).0;
        let f = file(&p);
        let storeys: BTreeSet<&str> = p
            .levels
            .iter()
            .map(|l| l.id.as_str())
            .chain([BASE, ROOF])
            .collect();
        for s in (f.loads.iter().map(|l| &l.storey))
            .chain(f.surfaces.iter().map(|s| &s.storey))
            .chain(f.elements.values().map(|e| &e.storey))
        {
            assert!(storeys.contains(s.as_str()), "{name}: {s}");
        }
        for l in &f.loads {
            // What a roof brings is the roof's, on whatever it comes down.
            let of_roof = l.what == LoadWhat::Roof || l.what == LoadWhat::Repair;
            assert_eq!(l.storey == ROOF, of_roof || on_roof(&p, &l.on), "{l:?}");
        }
        for (id, e) in &f.elements {
            let axes = e.axes.as_deref().unwrap_or_default();
            assert!(axes.contains('/'), "{name} {id}: {axes}");
            match id.split('-').next() {
                Some("ftg" | "pil") => assert_eq!(e.storey, BASE, "{name} {id}"),
                Some("col") => assert_eq!(e.storey, "lvl-1", "{name} {id}"),
                _ => assert_ne!(e.storey, BASE, "{name} {id}"),
            }
        }
        // A pile and its cap are where the column over them is.
        let axes = |id: &str| f.elements[id].axes.clone();
        for q in &p.structure.piles {
            let column = q.column.as_ref().map(|c| axes(c.as_str()));
            assert!(column.is_none_or(|c| c == axes(q.id.as_str())), "{q:?}");
        }
        let b = &p.structure.beams[0];
        let ends = [p.axes_at(&b.a), p.axes_at(&b.b)];
        let [x0, x1] = ends.each_ref().map(|e| e.split_once('/').unwrap().0);
        let y = ends[0].split_once('/').unwrap().1;
        assert_eq!(
            axes(b.id.as_str()).unwrap(),
            format!("{x0}\u{2013}{x1}/{y}")
        );
    }
}

fn on_roof(p: &Project, id: &str) -> bool {
    let beam = p.structure.beams.iter().find(|b| b.id.as_str() == id);
    beam.is_some_and(|b| b.kind == BeamKind::Roof)
}

/// A combination says in words what it is for and what acts in it.
#[test]
fn combinations_have_names() {
    let mut p = house("house-a");
    let cyrillic = |s: &str| s.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
    for l in Lang::ALL {
        let names: Vec<String> = sikkatu_model::lang::with(l, || {
            p.loads = loads(&p).0;
            let all = file(&p).combinations.into_iter();
            all.map(|c| c.name).collect()
        });
        assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), 18, "{l:?}");
        for n in &names {
            assert!(!n.contains('{') && !n.is_empty(), "{l:?}: {n}");
            assert_eq!(cyrillic(n), l == Lang::Ru, "{l:?}: {n}");
        }
        if l == Lang::En {
            let of = |i: usize| names[i - 1].as_str();
            assert_eq!(of(1), "Strength, long loads: the weight of the house");
            assert_eq!(
                of(8),
                "Strength: the weight of the house + people and furniture + work on the roof (90 %)"
            );
            assert_eq!(
                of(14),
                "Sag, long loads: the weight of the house + work on the roof (35 %) + people and furniture (33 %)"
            );
        }
    }
}

/// People by the use of the room: 1.5 kPa in a bedroom, 3.0 on the stair.
#[test]
fn people_load_a_floor_by_its_use() {
    let p = house("house-a");
    let (l, _) = loads(&p);
    let mut seen = 0;
    for x in &l.cases[3].loads {
        let Load::Area { from, kpa, .. } = x else {
            continue;
        };
        let room = p
            .arch
            .spaces
            .iter()
            .find(|s| Some(s.id.as_str()) == from.as_deref());
        assert!(matches!(
            room.unwrap().kind,
            RoomKind::Bedroom | RoomKind::Hall | RoomKind::Bathroom
        ));
        assert_eq!(kpa.0, 1.5);
        seen += 1;
    }
    assert_eq!(seen, 6);
    let stair = l.cases[3]
        .values
        .iter()
        .find(|v| v.of == ["stair"])
        .unwrap();
    assert_eq!((stair.value.0, stair.per), (3.0, LoadPer::Plan));
}

/// Without a word about snow there are no loads where some may fall; where it lies, the
/// larger design load rules the roof: 0.7 kPa of repair with 1.3 or the snow with 1.4.
#[test]
fn snow_rules_the_roof_where_it_is_the_larger() {
    let mut p = house("house-a");
    let sum = |l: &Loads| l.cases[4].loads.iter().map(Load::kn).sum::<f64>();
    let (repair, report) = loads(&p);
    assert_eq!(report.snow_kpa, None);
    // Somewhere in Russia: the same house, and nobody has said how much snow falls.
    p.site.utm_origin = None;
    for b in &mut p.geology.boreholes {
        (b.lat, b.lon) = (None, None);
    }
    p.design_settings.country = Some("ru".into());
    assert_eq!(build_loads(&p, 1).unwrap_err(), NoLoads::Snow);
    // The third region: 1.5 kPa on a roof of 5 degrees.
    p.site.snow = snow(1.5);
    let (l, report) = loads(&p);
    let c = &l.cases[4];
    assert_eq!(report.snow_kpa, Some(1.5));
    assert_eq!((c.gamma_f.0, c.long_share.0), (1.4, 0.5));
    assert_eq!(by_what(&l, 4).keys().collect::<Vec<_>>(), [&LoadWhat::Snow]);
    assert!((sum(&l) / sum(&repair) - 1.5 / 0.7).abs() < 1e-3);
    // 0.5 kPa asks less than those who mend the roof: 0.5 * 1.4 < 0.7 * 1.3.
    p.site.snow = snow(0.5);
    let (l, report) = loads(&p);
    assert_eq!((l.cases[4].gamma_f.0, report.snow_kpa), (1.3, Some(0.5)));
    assert_eq!(sum(&l), sum(&repair));
    // None falls there: the user has said so.
    p.site.snow = snow(0.0);
    assert_eq!(sum(&loads(&p).0), sum(&repair));
    // What a roof is called carries no snow: over one plane of 5 degrees there is no ridge.
    p.site.snow = snow(2.0);
    p.arch.roofs[0].kind = RoofKind::Gable;
    let (l, _) = loads(&p);
    assert_eq!(l.cases.len(), 5);
    assert!((sum(&l) / sum(&repair) - 2.0 / 0.7).abs() < 1e-3);
}

/// Other walls: the house weighs what it would when they are built so.
#[test]
fn the_house_with_other_walls() {
    let mut p = house("house-a");
    assert!(!walls_unsaid(&p), "its blocks came with the plan");
    let (was, _) = loads(&p);
    let mut last = 0.0;
    for kind in [Masonry::Aac, Masonry::HollowBlock, Masonry::Brick] {
        build_walls(&mut p, kind, 1);
        let (l, _) = loads(&p);
        let t = l.house_t.unwrap();
        assert_eq!(was.house_t_if[&kind], t, "{kind:?}");
        assert!(t.0 > last, "{kind:?}");
        last = t.0;
        assert_eq!(p.design_settings.walls, Some(kind));
        assert!(!walls_unsaid(&p));
    }
    // The generator's own blocks until the user says.
    build_walls(&mut p, Masonry::HollowBlock, 1);
    p.design_settings.walls = None;
    assert!(walls_unsaid(&p));
}

/// What comes to each column stays near the preliminary loads its piles were chosen for,
/// worked out apart from the program (`expected/struct.json`): not a tenth more.
#[test]
fn the_piles_were_chosen_for_these_loads() {
    let want: Value = serde_json::from_str(&fixture("house-a/expected/struct.json")).unwrap();
    let p = house("house-a");
    let (l, _) = loads(&p);
    let way = way_down(&p, &l);
    let mut heaviest = 0.0f64;
    for c in &p.structure.columns {
        let node = format!("{}/{}", c.node.x, c.node.y);
        let columns = want["columns"].as_array().unwrap();
        let chosen = columns.iter().find(|x| x["node"] == node.as_str()).unwrap();
        let chosen = chosen["load_kn"].as_f64().unwrap();
        let got = way.kn(c.id.as_str());
        assert!(
            (0.85..1.1).contains(&(got / chosen)),
            "{node}: {got} for {chosen}"
        );
        heaviest = heaviest.max(got);
        assert!((l.at_foot[&c.id].0 - got / 9.81).abs() <= 0.051, "{node}");
    }
    let most = l.heaviest.unwrap();
    assert!((most.column_t.0 - heaviest / 9.81).abs() <= 0.051);
    let pile = p.structure.piles.iter().map(|q| way.kn(q.id.as_str()));
    assert!((most.pile_t.unwrap().0 - pile.fold(0.0, f64::max) / 9.81).abs() <= 0.051);
}

/// A column in two parts: the lower one alone brings its load to the foundation, all of it.
#[test]
fn the_foundation_gets_the_lowest_columns() {
    let mut p = house("house-a");
    let was = loads(&p).0;
    let mut upper = p.structure.columns[0].clone();
    let lower = &mut p.structure.columns[0];
    (lower.top_z_mm, upper.bottom_z_mm) = (Mm(3200), Mm(3200));
    let foot = lower.id.clone();
    upper.id = ColId::new(99);
    p.structure.columns.push(upper);
    let l = loads(&p).0;
    assert_eq!(l.at_foot, was.at_foot);
    assert_eq!(l.heaviest, was.heaviest);
    let way = way_down(&p, &l);
    assert!(way.kn("col-99") > 0.0 && way.kn("col-99") < way.kn(foot.as_str()));
}

/// Made anew from the plan, no pile of a sample gets more than it may carry at its borehole:
/// the preliminary loads the piles were chosen by, with their margin, cover the ones the
/// house is analysed under.
#[test]
fn every_pile_holds_what_comes_to_it() {
    for name in ["house-a", "house-b"] {
        let p = house(name);
        let country = sikkatu_struct::place_of(&p).country;
        let (q, made) = sikkatu_struct::derive(&p, country, 1).unwrap();
        let way = way_down(&q, &loads(&q).0);
        for x in &q.structure.piles {
            let zone = made
                .zones
                .iter()
                .find(|z| z.borehole == x.borehole)
                .unwrap();
            let got = way.kn(x.id.as_str());
            assert!(
                got > 0.0 && got <= zone.allow_kn,
                "{name} {}: {got} {zone:?}",
                x.id
            );
        }
    }
}

/// No frame, and a frame that has lost what a wall and a room stand on.
#[test]
fn why_there_are_no_loads() {
    let mut p = house("house-a");
    // A slab and the beams round it.
    let gone = p.structure.slabs[0].clone();
    p.structure.slabs.remove(0);
    let NoLoads::OnNothing(ids) = build_loads(&p, 1).unwrap_err() else {
        panic!("something stands on nothing");
    };
    assert_eq!(ids, ["spc-5"]);
    p.structure.slabs.insert(0, gone);
    assert!(build_loads(&p, 1).is_ok());
    p.structure.columns.clear();
    assert_eq!(build_loads(&p, 1).unwrap_err(), NoLoads::NoFrame);
}

/// The house whose outside walls are panels of a factory: the landing of its stair stands on two
/// posts (PR 5.4).
fn of_panels() -> Project {
    let mut p = house("house-a");
    let wall = |m: &&mut sikkatu_model::Material| m.id.as_str() == "mat-3";
    let m = p.lib.materials.iter_mut().find(wall).unwrap();
    m.kind = sikkatu_model::MaterialKind::Panel;
    p
}

/// What the stairs bring at points, by where these are: from which stair, on what, kN of the
/// stairs themselves and of the people on them.
type AtPoints = BTreeMap<(i64, i64, String, String), [f64; 2]>;

fn at_points(l: &Loads) -> AtPoints {
    let mut out = AtPoints::new();
    for x in l.cases.iter().flat_map(|c| &c.loads) {
        let Load::Point {
            on,
            what,
            from: Some(from),
            at,
            kn,
        } = x
        else {
            continue;
        };
        let k = match what {
            LoadWhat::Stair => 0,
            LoadWhat::People => 1,
            _ => continue,
        };
        let place = (at.0 .0, at.1 .0, from.clone(), on.clone());
        out.entry(place).or_default()[k] += kn.0;
    }
    out
}

/// The landing of 1.9 x 0.9 m and half of each flight, 0.9 m wide and 2.0 and 1.75 m long, are
/// 3.3975 m2 with 3 kPa of people. The posts bring half of that each, and their own weight.
#[test]
fn a_landing_on_posts_presses_the_beam_under_them() {
    let sums = |l: &Loads| [1, 3].map(|k| by_what(l, k));
    let (walls, posts) = (loads(&house("house-a")).0, loads(&of_panels()).0);
    assert!(at_points(&walls).is_empty());
    let all = at_points(&posts);
    let places: Vec<_> = all
        .keys()
        .map(|(x, y, _, on)| (*x, *y, on.as_str()))
        .collect();
    assert_eq!(places, [(6950, 11_000, "ftg-28"), (8650, 11_000, "ftg-28")]);
    // From the grade beam at -100 to under the landing: nine risers of 17, less 200 mm.
    let high = 3.1 / 17.0 * 9.0 - 0.2 + 0.1;
    let own = 0.2 * 0.2 * high * 2500.0 * 9.80665e-3;
    let [stair, people] = [LoadWhat::Stair, LoadWhat::People];
    let (before, after) = (sums(&walls), sums(&posts));
    assert!((after[0][&stair] - before[0][&stair] - 2.0 * own).abs() < 0.01);
    assert!((after[1][&people] - before[1][&people]).abs() < 0.01);
    // Two ledges as deep as the beam, 300 mm along it and 225 mm beside it.
    let frame = [&walls, &posts].map(|l| by_what(l, 0)[&LoadWhat::Frame]);
    let ledges = 2.0 * 0.3 * 0.225 * 0.4 * 2500.0 * 9.80665e-3;
    assert!(
        (frame[1] - frame[0] - ledges).abs() < 0.01,
        "{frame:?}, {ledges}"
    );
    // What the wall of blocks takes of the stair is all the posts take.
    let on_wall: f64 = walls.cases[1]
        .loads
        .iter()
        .filter(|x| x.on() == "ftg-28" && x.what() == stair)
        .map(Load::kn)
        .sum();
    for [g, q] in all.values() {
        assert!((q - 3.3975 * 3.0 / 2.0).abs() < 0.01, "{q}");
        assert!(
            (g - on_wall / 2.0 - own).abs() < 0.01,
            "{g}, {on_wall}, {own}"
        );
    }
}

/// The posts of an upper stair stand over those of the lower one: all of them press the grade
/// beam at the same two places. Where a wall holds the lower landing they press that.
#[test]
fn stairs_over_each_other_press_one_beam() {
    let mut p = of_panels();
    // A third storey, only for the stair.
    let mut third = p.levels[1].clone();
    third.id = sikkatu_model::LvlId::new(3);
    third.elevation_mm = Mm(6200);
    let mut upper = p.arch.stairs[0].clone();
    upper.id = sikkatu_model::StrId::new(2);
    upper.from = p.levels[1].id.clone();
    upper.to = third.id.clone();
    p.levels.push(third);
    p.arch.stairs.push(upper);
    let all = at_points(&loads(&p).0);
    let of = |from: &str| -> Vec<_> {
        let here = all.iter().filter(|(k, _)| k.2 == from);
        here.map(|((x, y, _, on), q)| ((*x, *y, on.as_str()), *q))
            .collect()
    };
    let (low, high) = (of("str-1"), of("str-2"));
    assert_eq!((low.len(), high.len()), (2, 2));
    for (a, b) in low.iter().zip(&high) {
        assert_eq!(a.0, b.0);
        // The upper post is 2900 mm high, the lower one 1541.
        let more = 0.04 * (3.1 - 0.2 - (3.1 / 17.0 * 9.0 - 0.1)) * 2500.0 * 9.80665e-3;
        assert!((b.1[0] - a.1[0] - more).abs() < 0.01, "{a:?}, {b:?}");
        assert!((b.1[1] - a.1[1]).abs() < 0.01);
    }

    // The wall of the lower storey is of blocks again: all of it lies on that.
    let mut blocks = p.lib.materials[2].clone();
    blocks.id = sikkatu_model::MatId::new(9);
    blocks.kind = sikkatu_model::MaterialKind::Masonry;
    let mut ty = p.lib.wall_types[0].clone();
    ty.id = sikkatu_model::WtpId::new(9);
    ty.material = blocks.id.clone();
    let wall = p.arch.walls.iter_mut().find(|w| w.id.as_str() == "wal-7");
    wall.unwrap().wall_type = ty.id.clone();
    p.lib.materials.push(blocks);
    p.lib.wall_types.push(ty);
    let l = loads(&p).0;
    assert!(at_points(&l).is_empty());
    let lines = |case: usize| -> f64 {
        let here = l.cases[case].loads.iter().filter(|x| {
            let from = matches!(x, Load::Line { from: Some(from), .. } if from == "str-2");
            from && x.on() == "ftg-28"
        });
        here.map(Load::kn).sum()
    };
    let sum = |k: usize| high.iter().map(|q| q.1[k]).sum::<f64>();
    assert!((lines(1) - sum(0)).abs() < 0.02, "{} {}", lines(1), sum(0));
    assert!((lines(3) - sum(1)).abs() < 0.02, "{} {}", lines(3), sum(1));
}
