// SPDX-License-Identifier: AGPL-3.0-or-later
//! The ways snow lies on the roofs of a house (PR 5.7), against sums by hand: as it falls, on
//! either side of a ridge, on every side of a hip, in a valley; and the cases of the loads that
//! follow, one in place of another.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use sikkatu_model::lang::with;
use sikkatu_model::loads_file::{ModelFile, ONE_OF, VERSION};
use sikkatu_model::{
    from_json_str, one_of, sha256_hex, Deg, Fact, Lang, LcId, Load, LoadNature, LoadWhat, Loads,
    Mm, Project, Real, RofId, Roof, RoofKind, RoofPlane, Side, Snow, Source, Xyz,
};
use sikkatu_norms::{package, CaseSpec, NormPackage};
use sikkatu_struct::{build_loads, loads_file, snow_ways, way_down, Lies, Patch, Snowfall};

fn norms() -> &'static dyn NormPackage {
    package("sp-ru").unwrap()
}

fn sample(name: &str) -> Project {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
    from_json_str(&std::fs::read_to_string(dir.join(name).join("project.json")).unwrap()).unwrap()
}

/// A project with nothing over its ground but these roofs.
fn under(roofs: Vec<Roof>) -> Project {
    let mut p = sample("house-a");
    p.arch = Default::default();
    p.arch.roofs = roofs;
    p
}

type Ring = Vec<(i64, i64)>;

/// A roof of these planes: the height of a corner by its place.
fn roof(rings: &[Ring], z: impl Fn((i64, i64)) -> i64) -> Roof {
    let plane = |ring: &Ring| RoofPlane {
        points: ring.iter().map(|q| Xyz::new(q.0, q.1, z(*q))).collect(),
    };
    Roof {
        id: RofId::new(1),
        kind: RoofKind::Hip,
        slope_deg: Deg(0.0),
        edge: None,
        overhang_mm: Mm(0),
        thickness_mm: None,
        planes: rings.iter().map(plane).collect(),
        drains: Vec::new(),
        origin: None,
    }
}

/// Two slopes over 10 by 8 m with the ridge along x, `rise` high, the south one first.
fn gable(rise: i64) -> Roof {
    let rings = [
        vec![(0, 0), (10_000, 0), (10_000, 4000), (0, 4000)],
        vec![(10_000, 8000), (0, 8000), (0, 4000), (10_000, 4000)],
    ];
    roof(&rings, |q| if q.1 == 4000 { 3000 + rise } else { 3000 })
}

/// Four slopes over 10 by 8 m: south, east, north, west.
fn hip(rise: i64) -> Roof {
    let (a, b, c, d) = ((0, 0), (10_000, 0), (10_000, 8000), (0, 8000));
    let (e, f) = ((4000, 4000), (6000, 4000));
    let rings = [
        vec![a, b, f, e],
        vec![b, c, f],
        vec![c, d, e, f],
        vec![d, a, e],
    ];
    roof(&rings, |q| if q.1 == 4000 { 3000 + rise } else { 3000 })
}

/// An L of two wings 5 m wide under one hip roof (`tests/roof/rf03.json`): the planes look
/// south, east, north, east, north, west.
fn ell(rise: i64) -> Roof {
    let r = [
        (0, 0),
        (10_000, 0),
        (10_000, 5000),
        (5000, 5000),
        (5000, 10_000),
        (0, 10_000),
    ];
    let (c, e, n) = ((2500, 2500), (7500, 2500), (2500, 7500));
    let rings = [
        vec![r[0], r[1], e, c],
        vec![r[1], r[2], e],
        vec![r[2], r[3], c, e],
        vec![r[3], r[4], n, c],
        vec![r[4], r[5], n],
        vec![r[5], r[0], c, n],
    ];
    roof(&rings, |q| {
        if [c, e, n].contains(&q) {
            3000 + rise
        } else {
            3000
        }
    })
}

/// The rise of a slope of so many degrees over `run`, whole millimetres.
fn rise(run: f64, deg: f64) -> i64 {
    (run * libm::tan(deg.to_radians())).round() as i64
}

fn ways(roofs: Vec<Roof>, ground_kpa: f64) -> Snowfall {
    snow_ways(&under(roofs), norms(), ground_kpa)
}

/// The kilopascals on each plane of the first roof, where it is even on the whole of it.
fn kpa(l: &Lies) -> Vec<f64> {
    let one = |on: &Vec<Patch>| {
        assert_eq!(on.len(), 1, "{on:?}");
        (on[0].kpa * 1e6).round() / 1e6
    };
    l.on[0].iter().map(one).collect()
}

/// What lies on the roofs, kN.
fn kn(l: &Lies) -> f64 {
    let all = l.on.iter().flatten().flatten();
    all.map(|q| q.kpa * q.contour.area() as f64 * 1e-6).sum()
}

fn sides(s: &Snowfall) -> Vec<Option<Side>> {
    s.ways.iter().map(|l| l.more_on).collect()
}

fn near(got: f64, want: f64, off: f64, what: &str) {
    assert!((got - want).abs() <= off, "{what}: {got} for {want}");
}

/// Over a ridge of 25 degrees the wind carries a quarter of 1.5 kPa to the one side or to the
/// other: 1.875 and 1.125, the same in all. Flatter than 15 degrees and steeper than 40 it lies
/// as it falls. Guards keep all of it on the roof, however steep: without them only two thirds
/// would stay on 40 degrees and none on 60.
#[test]
fn snow_is_carried_over_a_ridge() {
    let s = ways(vec![gable(rise(4000.0, 25.0))], 1.5);
    assert_eq!(sides(&s), [None, Some(Side::N), Some(Side::S)]);
    let on: Vec<Vec<f64>> = s.ways.iter().map(kpa).collect();
    assert_eq!(on, [[1.5, 1.5], [1.125, 1.875], [1.875, 1.125]]);
    for l in &s.ways {
        near(kn(l), 80.0 * 1.5, 1e-9, "all of the snow");
    }
    assert!(!s.at_wall && !s.in_valley);
    for (deg, count) in [
        (10.0, 1),
        (14.9, 1),
        (15.0, 3),
        (40.0, 3),
        (40.1, 1),
        (45.0, 1),
        (62.0, 1),
    ] {
        let s = ways(vec![gable(rise(4000.0, deg))], 1.5);
        assert_eq!(s.ways.len(), count, "{deg}");
        assert_eq!(kpa(&s.ways[0]), [1.5, 1.5], "as it falls, {deg}");
    }
    // Where none falls it lies no way but one.
    assert_eq!(ways(vec![gable(1000)], 0.0).ways.len(), 1);
}

/// A hip has two pairs of slopes, and the wind may blow along the house and across it: on the
/// two sides it does not blow over the snow stays as it fell.
#[test]
fn snow_is_carried_to_every_side_of_a_hip() {
    let s = ways(vec![hip(rise(4000.0, 30.0))], 2.0);
    let all = [Side::N, Side::E, Side::S, Side::W].map(Some);
    assert_eq!(sides(&s), [&[None], &all[..]].concat());
    // South, east, north, west.
    let on: Vec<Vec<f64>> = s.ways.iter().map(kpa).collect();
    let want = [
        [2.0, 2.0, 2.0, 2.0],
        [1.5, 2.0, 2.5, 2.0],
        [2.0, 2.5, 2.0, 1.5],
        [2.5, 2.0, 1.5, 2.0],
        [2.0, 1.5, 2.0, 2.5],
    ];
    assert_eq!(on, want);
}

/// The wind takes each plane by its own angle: sides steep at the ridge and flatter at the
/// eaves, all of them under the same snow, which guards hold on the steep ones. Where the
/// wind comes from it takes only from the planes of 15 to 40 degrees; where it goes every plane
/// has more, the flat one too.
#[test]
fn the_wind_takes_from_each_plane_by_its_angle() {
    let rings = [
        vec![(0, 0), (9000, 0), (9000, 2000), (0, 2000)],
        vec![(0, 2000), (9000, 2000), (9000, 4000), (0, 4000)],
        vec![(0, 4000), (9000, 4000), (9000, 6000), (0, 6000)],
        vec![(0, 6000), (9000, 6000), (9000, 8000), (0, 8000)],
    ];
    let of = |low: f64, high: f64| -> Vec<Vec<f64>> {
        let (low, high) = (rise(2000.0, low), rise(2000.0, high));
        let up = |q: (i64, i64)| match q.1 {
            0 | 8000 => 3000,
            4000 => 3000 + low + high,
            _ => 3000 + low,
        };
        let s = ways(vec![roof(&rings, up)], 1.0);
        s.ways.iter().map(kpa).collect()
    };
    // From the south eaves over the ridge to the north ones. The wind takes none of what lies
    // on 45 degrees.
    let want = [
        [1.0, 1.0, 1.0, 1.0],
        [0.75, 1.0, 1.25, 1.25],
        [1.25, 1.25, 1.0, 0.75],
    ];
    assert_eq!(of(20.0, 45.0), want);
    let want = [
        [1.0, 1.0, 1.0, 1.0],
        [1.0, 0.75, 1.25, 1.25],
        [1.25, 1.25, 0.75, 1.0],
    ];
    assert_eq!(of(12.0, 30.0), want);
    // Too flat for the wind to matter.
    assert_eq!(of(5.0, 12.0), [[1.0; 4]]);
}

/// The valley of an L: over the 2.5 m above it, 3.125 m² of each of the two planes, a slope of
/// 30 degrees has twice the snow at the line of the valley and less and less up to the ridge,
/// half as much more in all; the lower half of a rafter 1.75 times and the upper one 1.25.
#[test]
fn snow_gathers_in_a_valley() {
    let s = ways(vec![ell(rise(2500.0, 30.0))], 2.0);
    let all = [Side::N, Side::E, Side::S, Side::W].map(Some);
    assert_eq!(sides(&s), [&[None], &all[..]].concat());
    assert!(s.in_valley);
    let falls = &s.ways[0].on[0];
    let count: Vec<usize> = falls.iter().map(Vec::len).collect();
    assert_eq!(count, [1, 1, 3, 3, 1, 1]);
    for on in [&falls[2], &falls[3]] {
        let of: Vec<(f64, i128)> = on.iter().map(|q| (q.kpa, q.contour.area())).collect();
        // 1.5625 m² each, and the 9.375 m² beside them.
        assert_eq!(of, [(3.5, 1_562_500), (2.5, 1_562_500), (2.0, 9_375_000)]);
    }
    // The lower half of the rafters, from the line of the valley.
    let corners = falls[2][0].contour.points().iter().map(|q| (q.x, q.y));
    let corners: BTreeSet<(i64, i64)> = corners.collect();
    let want = [(2500, 2500), (5000, 3750), (5000, 5000)];
    assert_eq!(corners, BTreeSet::from(want));
    near(kn(&s.ways[0]), 2.0 * (75.0 + 3.125), 1e-9, "all the snow");
    // The wind carries it by the sides, out of the valley.
    let on: Vec<Vec<f64>> = s.ways[1..].iter().map(kpa).collect();
    assert_eq!(on[0], [1.5, 2.0, 2.5, 2.0, 2.5, 2.0]);
    assert_eq!(on[1], [2.0, 2.5, 2.0, 2.5, 2.0, 1.5]);
}

fn snowed(name: &str, kpa: f64) -> Project {
    let mut p = sample(name);
    let said = Source::Assumption {
        reason: "test".into(),
    };
    let ground_kpa = Real(kpa);
    p.site.snow = Some(Fact::new(
        Snow {
            ground_kpa,
            region: None,
        },
        said,
    ));
    p
}

fn sum(l: &Loads, case: usize) -> f64 {
    l.cases[case].loads.iter().map(Load::kn).sum()
}

/// The two gables of `house-b` under 2 kPa: a case for each way the snow lies, all of it comes
/// to the beams and to the piles, and the frame never bears two of them at once.
#[test]
fn every_way_is_a_case_in_place_of_the_others() {
    let mut p = snowed("house-b", 2.0);
    let s = snow_ways(&p, norms(), 2.0);
    let (l, report) = with(Lang::En, || build_loads(&p, 1).unwrap());
    assert_eq!(report.snow_kpa, Some(2.0));
    assert_eq!(l.cases.len(), 4 + s.ways.len());
    assert!(s.ways.len() >= 3, "{:?}", sides(&s));
    let side = BTreeMap::from([("N", "north"), ("E", "east"), ("S", "south"), ("W", "west")]);
    for (k, lies) in s.ways.iter().enumerate() {
        let c = &l.cases[4 + k];
        assert_eq!(c.id, LcId::new(5 + k as u64));
        assert_eq!(c.instead_of, (k > 0).then(|| LcId::new(5)));
        assert_eq!(
            (c.nature, c.gamma_f.0, c.long_share.0),
            (LoadNature::Short, 1.4, 0.5)
        );
        let name = match lies.more_on {
            None => "Snow lies evenly".to_string(),
            Some(s) => format!(
                "Snow, more on the {} slope",
                side[format!("{s:?}").as_str()]
            ),
        };
        assert_eq!(c.name, name);
        assert!(c.loads.iter().all(|x| x.what() == LoadWhat::Snow));
        near(sum(&l, 4 + k), kn(lies), 0.002 * kn(lies), &c.name);
        near(c.total_kn.0, sum(&l, 4 + k), 0.051, &c.name);
        // The numbers it is made with: the ground, and the two slopes; beside the snow as it
        // falls those who mend the roof.
        let values: Vec<f64> = c.values.iter().map(|v| v.value.0).collect();
        let want = if k > 0 {
            &[2.0, 2.5, 1.5][..]
        } else {
            &[0.7, 2.0]
        };
        assert!(values.starts_with(want), "{values:?}");
    }
    p.loads = l.clone();
    let groups = one_of(&l.cases);
    assert_eq!(groups.len(), 5);
    assert_eq!(groups[4], (4..l.cases.len()).collect::<Vec<_>>());
    let way = way_down(&p, &l);
    let piles = || p.structure.piles.iter().map(|q| q.id.as_str());
    for case in 0..l.cases.len() {
        let got: f64 = piles().map(|q| way.through[q][case]).sum();
        near(
            got,
            sum(&l, case),
            1e-6 * sum(&l, case).max(1.0),
            "the piles",
        );
    }
    // What a pile bears together has the snow once: the way that brings the most.
    for q in piles() {
        let v = &way.through[q];
        let most = v[4..].iter().copied().fold(f64::NEG_INFINITY, f64::max);
        near(way.kn(q), v[..4].iter().sum::<f64>() + most, 1e-9, q);
    }
    let specs: Vec<CaseSpec> = l.cases.iter().map(CaseSpec::from).collect();
    for c in norms().combinations(&specs) {
        assert!(
            c.terms.iter().filter(|t| t.0.number() >= 5).count() <= 1,
            "{c:?}"
        );
    }
    // The file for a program that draws: it cannot be read as if all of it lay at once.
    let model = || ModelFile {
        file: "model.ifc".into(),
        sha256: sha256_hex(b"a model"),
    };
    let file = loads_file(&p, model(), &|id| id.to_string(), None).unwrap();
    assert_eq!(file.version, ONE_OF);
    let instead: Vec<bool> = file.cases.iter().map(|c| c.instead_of.is_some()).collect();
    assert_eq!(instead[..5], [false; 5]);
    assert!(instead[5..].iter().all(|x| *x));
    for (k, lies) in s.ways.iter().enumerate() {
        let id = LcId::new(5 + k as u64);
        let on = file.surfaces.iter().filter(|x| x.case == id);
        assert_eq!(on.count(), lies.on.iter().flatten().flatten().count());
    }
    // Without snow the house has its five cases and the file its first version.
    p.site.snow = None;
    let (l, _) = build_loads(&p, 1).unwrap();
    assert_eq!(l.cases.len(), 5);
    assert!(l.cases.iter().all(|c| c.instead_of.is_none()));
    p.loads = l;
    let file = loads_file(&p, model(), &|id| id.to_string(), None).unwrap();
    assert_eq!(file.version, VERSION);
}

/// Where little snow falls those who mend the roof ask more than the snow as it falls, and the
/// snow the wind has gathered on one side more than they do: 0.6 kPa with 1.4 is less than 0.7
/// with 1.3, and 0.75 is more.
#[test]
fn little_snow_counts_where_it_is_gathered() {
    let p = snowed("house-b", 0.6);
    let (l, _) = with(Lang::En, || build_loads(&p, 1).unwrap());
    let last: Vec<(&str, f64)> = l.cases[4..]
        .iter()
        .map(|c| (c.name.as_str(), c.gamma_f.0))
        .collect();
    assert_eq!(last[0], ("Work on the roof", 1.3));
    assert!(last.len() >= 3);
    assert!(last[1..]
        .iter()
        .all(|c| c.0.starts_with("Snow, more on the ") && c.1 == 1.4));
    // Half a kilopascal does not, whatever the wind does.
    let p = snowed("house-b", 0.5);
    assert_eq!(build_loads(&p, 1).unwrap().0.cases.len(), 5);
}
