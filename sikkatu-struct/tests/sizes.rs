// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sizes beyond those of the rules (PR 5.3): the concretes a frame can be of, the least sizes the
//! cycle of design asks for, and those a person has fixed beside them. How a whole house takes
//! fixed sizes is in `sikkatu-ops/tests/design_set.rs`.

use std::path::PathBuf;

use sikkatu_model::{from_json_str, FixedSize, Mm, Project, SizeWord, Source};
use sikkatu_struct::{
    derive, derive_grown, limits, mix, mix_name, mixes, part_of, place_of, size_of, step, Grown,
    LineOf, Part, Size,
};

fn sample(name: &str) -> Project {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../tests/fixtures/{name}/project.json"));
    from_json_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn fixed(of: &str, [b, h]: [i64; 2]) -> FixedSize {
    FixedSize {
        of: of.into(),
        thickness_mm: None,
        b_mm: Some(Mm(b)),
        h_mm: Some(Mm(h)),
        source: Source::User {
            op: std::num::NonZeroU64::MIN,
            quote: "so it is to be".into(),
        },
    }
}

/// Whatever name of a concrete an answer has given may come back in the next call: the grade the
/// country sells, the class of the norms, or both as they are listed.
#[test]
fn a_concrete_by_any_of_its_names() {
    let p = sample("house-b");
    let place = place_of(&p);
    let norms = sikkatu_norms::package("sp-ru").unwrap();
    let all = mixes(place.country, norms);
    assert!(all.len() > 3, "{all:?}");
    let sold = ("fc' 280 ksc".to_string(), "B30".to_string());
    for said in ["fc' 280 ksc", "B30", "fc' 280 ksc (B30)", " b30 ", "280"] {
        assert_eq!(
            mix(place.country, norms, said),
            Some(sold.clone()),
            "{said}"
        );
    }
    for m in &all {
        assert_eq!(mix(place.country, norms, &mix_name(m)).as_ref(), Some(m));
    }
    for said in ["fc' 285 ksc", "B999", ""] {
        assert_eq!(mix(place.country, norms, said), None, "{said}");
    }
}

/// What has grown is the least there may be, the beams of a line have one size, and what a
/// person has fixed is as it was said.
#[test]
fn grown_sizes_beside_fixed_ones() {
    let mut p = sample("house-b");
    let place = place_of(&p);
    let country = place.country.clone();
    let (first, _) = derive(&p, &country, 1).unwrap();
    let of = |id: &str| part_of(&first, id).unwrap();
    let line = match of("bem-13") {
        Part::Beam(line) => line,
        other => panic!("{other:?}"),
    };
    // The two beams of a floor along one line are one part, those of the roof another.
    assert_eq!(of("bem-14"), Part::Beam(line));
    assert_eq!(
        of("bem-31"),
        Part::Beam(LineOf {
            deck: line.deck + 1,
            ..line
        })
    );
    let sides = |b: i64, h: i64| Size::Sides([b, h]);
    let mut grown = Grown::default();
    grown.sizes.insert(of("col-6"), sides(350, 300));
    grown.sizes.insert(of("bem-13"), sides(250, 600));
    // Less than the rules give is no smaller than these.
    grown.sizes.insert(of("bem-1"), sides(200, 200));
    p.design_settings.sizes = vec![fixed("col-6", [300, 400]), fixed("col-7", [350, 350])];
    p.structure = first.structure.clone();
    p.lib = first.lib.clone();
    let (now, report) = derive_grown(&p, &country, 2, &grown).unwrap();
    let size = |id: &str| size_of(&now, id).unwrap();
    assert_eq!(
        (size("bem-13"), size("bem-14")),
        (sides(250, 600), sides(250, 600))
    );
    assert_eq!(size("bem-31"), size_of(&first, "bem-31").unwrap());
    assert_eq!(size("bem-1"), size_of(&first, "bem-1").unwrap());
    assert_eq!(
        (size("col-6"), size("col-7")),
        (sides(300, 400), sides(350, 350))
    );
    assert_eq!(size("col-1"), sides(300, 300));
    let on: Vec<&str> = report.fixed.iter().map(|f| f.of.as_str()).collect();
    assert_eq!(on, ["col-6", "col-7"]);
}

/// The rules make a beam 1 / 2.5 of its depth wide, but no wider than two legs of a stirrup hold:
/// 300 mm and not 400 for a grade beam a metre deep. What has grown in width itself is as wide.
#[test]
fn a_deep_beam_stays_narrow() {
    let p = sample("house-a");
    let country = place_of(&p).country.clone();
    let (first, _) = derive(&p, &country, 1).unwrap();
    let grade = |f: &&sikkatu_model::Footing| f.section.is_some();
    let id = first
        .structure
        .footings
        .iter()
        .find(grade)
        .unwrap()
        .id
        .to_string();
    for (want, is) in [([250, 1000], [300, 1000]), ([320, 600], [320, 600])] {
        let mut grown = Grown::default();
        let part = part_of(&first, &id).unwrap();
        grown.sizes.insert(part, Size::Sides(want));
        let (now, _) = derive_grown(&p, &country, 1, &grown).unwrap();
        assert_eq!(size_of(&now, &id), Some(Size::Sides(is)), "{want:?}");
    }
}

/// Under a beam one walks upright: in a storey of 2.7 m none grows deeper than 600 mm, while in
/// one of 3.1 m the same one may be 900 mm deep.
#[test]
fn a_beam_leaves_room_to_walk_under_it() {
    for (storey, deep) in [(3100, 900), (2700, 600)] {
        let mut p = sample("house-b");
        p.levels[0].height_mm = Mm(storey);
        p.levels[1].elevation_mm = Mm(storey);
        let country = place_of(&p).country.clone();
        let (first, _) = derive(&p, &country, 1).unwrap();
        // A line with no opening under it.
        let mut grown = Grown::default();
        let id = "bem-13";
        grown
            .sizes
            .insert(part_of(&first, id).unwrap(), Size::Sides([300, 900]));
        let (now, _) = derive_grown(&p, &country, 1, &grown).unwrap();
        assert_eq!(
            size_of(&now, id),
            Some(Size::Sides([300, deep])),
            "{storey}"
        );
    }
}

/// Every kind may grow by whole steps from its least size to its largest.
#[test]
fn limits_are_whole_steps_apart() {
    for word in [
        SizeWord::Columns,
        SizeWord::Beams,
        SizeWord::Slabs,
        SizeWord::GradeBeams,
        SizeWord::Caps,
        SizeWord::Raft,
    ] {
        let pairs = match limits(word) {
            [Size::Sides(a), Size::Sides(b)] => vec![(a[0], b[0]), (a[1], b[1])],
            [Size::Thick(a), Size::Thick(b)] => vec![(a, b)],
            other => panic!("{other:?}"),
        };
        for (least, most) in pairs {
            assert!(least < most, "{word:?}");
            assert_eq!((least % 10, most % 10), (0, 0), "{word:?}");
            assert!(step(word) >= 10, "{word:?}");
        }
    }
}

/// A larger column under a slope ends lower, and the others of its row with it: the beams under
/// the ridge still go from head to head. By hand: the roof of the house is 7879 mm high over its
/// ridge and falls by 1959 mm in 4200; the columns stand 1200 mm from the ridge, their far sides
/// 150 mm farther, and 200 mm with a side of 400: 7249 and 7226 mm, in whole tens.
#[test]
fn the_heads_under_a_ridge_stay_level() {
    let mut p = sample("house-b");
    let country = place_of(&p).country;
    let mut high = |sizes: Vec<FixedSize>, op: u64| -> Vec<i64> {
        p.design_settings.sizes = sizes;
        p = derive(&p, country, op).unwrap().0;
        let beams = p.structure.beams.iter().filter_map(|b| b.top_z_mm);
        beams.map(|z| z.0).collect()
    };
    assert_eq!(high(Vec::new(), 1), [7240; 3]);
    assert_eq!(high(vec![fixed("col-7", [300, 400])], 2), [7220; 3]);
}
