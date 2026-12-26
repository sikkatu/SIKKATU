// SPDX-License-Identifier: AGPL-3.0-or-later
//! The timber or steel frame of a roof (PR 5.7) against sums by hand, and what holds for every
//! roof: it comes down whole, its members lie in their planes, none needs more than its
//! strength, and the check of `sikkatu-verify`, which reckons it another way, finds nothing.

use std::collections::BTreeMap;
use std::path::PathBuf;

use sikkatu_model::rafters::{
    Detail, Fix, FootKind, JointKind, Part, PartKind, RafterKind, RoofFrame, RoofGiven, Thing,
    What, Why,
};
use sikkatu_model::roof::{measure, slopes_of, Slope};
use sikkatu_model::{
    from_json_str, sha256_hex, Deg, Fact, GrdId, GridAxis, GridDir, Level, LvlId, Mm, Project,
    Real, RofId, Roof, RoofEdge, RoofKind, RoofPlane, RoomKind, Snow, Source, Space, SpcId, WalId,
    Wall, WtpId, Xy, Xyz,
};
use sikkatu_norms::weights::{weights, G};
use sikkatu_solve::roof::{frame, snow_held, Given, Refused};
use sikkatu_struct::{derive, place_of, snow_ways};
use sikkatu_verify::rafters::issues;

/// The top of the walls.
const TOP: i64 = 3000;

/// A roof over the axes `0, 0, w, d` whose slopes rise by `tan` on a millimetre, along the
/// eaves by `edge.0` up to `edge.1` in from the axes; `o` beyond them. A gable and a shed rise
/// along y.
fn roof(kind: RoofKind, w: i64, d: i64, o: i64, tan: f64, edge: Option<(f64, i64)>) -> Roof {
    let half = if kind == RoofKind::Hip { w.min(d) } else { d } / 2;
    let up = |t: i64| match edge {
        Some((low, to)) if t > to => low * to as f64 + tan * (t - to) as f64,
        Some((low, _)) => low * t as f64,
        None => tan * t as f64,
    };
    let at = |x: i64, y: i64, t: i64| Xyz::new(x, y, TOP + up(t).round() as i64);
    // The lines in from the eaves the planes end at.
    let mut lines = vec![-o];
    lines.extend(edge.map(|e| e.1));
    lines.push(match kind {
        RoofKind::Shed => d + o,
        _ => half,
    });
    let mut planes = Vec::new();
    let mut put = |points: Vec<Xyz>| {
        let mut points = points;
        points.dedup();
        planes.push(RoofPlane { points });
    };
    for t in lines.windows(2) {
        let (a, b) = (t[0], t[1]);
        match kind {
            RoofKind::Hip => {
                put(vec![
                    at(a, a, a),
                    at(w - a, a, a),
                    at(w - b, b, b),
                    at(b, b, b),
                ]);
                put(vec![
                    at(w - a, a, a),
                    at(w - a, d - a, a),
                    at(w - b, d - b, b),
                    at(w - b, b, b),
                ]);
                put(vec![
                    at(w - a, d - a, a),
                    at(a, d - a, a),
                    at(b, d - b, b),
                    at(w - b, d - b, b),
                ]);
                put(vec![
                    at(a, d - a, a),
                    at(a, a, a),
                    at(b, b, b),
                    at(b, d - b, b),
                ]);
            }
            _ => {
                put(vec![
                    at(-o, a, a),
                    at(w + o, a, a),
                    at(w + o, b, b),
                    at(-o, b, b),
                ]);
                if kind == RoofKind::Gable {
                    put(vec![
                        at(w + o, d - a, a),
                        at(-o, d - a, a),
                        at(-o, d - b, b),
                        at(w + o, d - b, b),
                    ]);
                }
            }
        }
    }
    let deg = |tan: f64| Deg(libm::atan(tan).to_degrees());
    Roof {
        id: RofId::new(1),
        kind,
        slope_deg: deg(tan),
        edge: edge.map(|e| RoofEdge {
            slope_deg: deg(e.0),
            depth_mm: Mm(e.1),
        }),
        overhang_mm: Mm(o),
        thickness_mm: None,
        planes,
        origin: None,
    }
}

/// One storey 3 m high under the roof `r` on the ground of `house-a`, columns where the lines
/// `xs` and `ys` cross; the first and the last of them are its walls.
fn house(xs: &[i64], ys: &[i64], r: Roof) -> Project {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
    let text = std::fs::read_to_string(dir.join("house-a/project.json")).unwrap();
    let mut p = from_json_str(&text).unwrap();
    p.structure = Default::default();
    p.lib.sections.clear();
    p.arch = Default::default();
    p.brief.program.clear();
    p.levels = vec![Level {
        id: LvlId::new(1),
        name: "1".into(),
        elevation_mm: Mm(0),
        height_mm: Mm(TOP),
        origin: None,
    }];
    p.grid.clear();
    let last = |v: &[i64]| v[v.len() - 1];
    let (w, d) = (last(xs), last(ys));
    for (dir, at, to) in [(GridDir::X, xs, d), (GridDir::Y, ys, w)] {
        for (i, pos) in at.iter().enumerate() {
            p.grid.push(GridAxis {
                id: GrdId::new(p.grid.len() as u64 + 1),
                label: format!("{dir:?}{i}"),
                dir,
                pos_mm: Mm(*pos),
                from_mm: Mm(0),
                to_mm: Mm(to),
                origin: None,
            });
        }
    }
    let ring = [(0, 0), (w, 0), (w, d), (0, d)];
    p.arch.spaces.push(Space {
        id: SpcId::new(1),
        level: LvlId::new(1),
        kind: RoomKind::Living,
        name: "room".into(),
        contour: ring.iter().map(|q| Xy::new(q.0, q.1)).collect(),
        net_area_m2: Real(1.0),
        open_sides: Default::default(),
        origin: None,
    });
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        p.arch.walls.push(Wall {
            id: WalId::new(i as u64 + 1),
            level: LvlId::new(1),
            a: Xy::new(a.0, a.1),
            b: Xy::new(b.0, b.1),
            wall_type: WtpId::new(1),
            height_mm: Mm(TOP),
            height_b_mm: None,
            bends: Vec::new(),
            external: true,
            load_bearing: false,
            origin: None,
        });
    }
    p.arch.roofs.push(r);
    derive(&p, place_of(&p).country, 1).unwrap().0
}

const COVERING: f64 = 0.6;

/// Battens of 50 x 50 mm every 340 mm under tiles, kPa.
const BATTENS: f64 = 0.05 * 0.05 * 500.0 * G / 1000.0 / 0.34;

/// What the roof of `p` is chosen for: under `snow` kPa on the ground, lying as it does on the
/// frame of the house.
fn given(p: &Project, material: RafterKind, snow: f64) -> Given {
    let norms = sikkatu_norms::package("sp-ru").unwrap();
    let ways = snow_ways(p, norms, snow).ways;
    let most = |on: &Vec<sikkatu_struct::Patch>| on.iter().map(|q| q.kpa).fold(0.0, f64::max);
    Given {
        material,
        spacing_mm: None,
        place: RoofGiven {
            snow_kpa: snow,
            wind_kpa: 0.38,
            hot: false,
            tiles: true,
        },
        covering_kpa: COVERING,
        snow: ways
            .iter()
            .map(|w| w.on[0].iter().map(most).collect())
            .collect(),
        repair_kpa: 0.7,
        snow_gamma: 1.4,
        repair_gamma: 1.3,
        norms: sha256_hex(b"norms"),
    }
}

/// The same as `roof.run` has it: the covering by its layers, and guards that keep the snow on a
/// steep slope.
fn as_run(p: &Project, material: RafterKind, snow: f64) -> Given {
    let norms = sikkatu_norms::package("sp-ru").unwrap();
    let mut g = given(p, material, snow);
    let roof = &p.arch.roofs[0];
    let laid = weights().roof(roof.kind).layers.iter();
    let kg: f64 = laid.filter(|l| l.key != "rafters").map(|l| l.kg_m2).sum();
    g.covering_kpa = kg * G / 1000.0;
    for way in &mut g.snow {
        for (kpa, s) in way.iter_mut().zip(slopes_of(roof)) {
            *kpa *= norms.snow_on_roof(1.0, snow_held(s.degrees()))
                / norms.snow_on_roof(1.0, s.degrees());
        }
    }
    g
}

fn framed(p: &Project, material: RafterKind, snow: f64) -> RoofFrame {
    frame(p, &p.arch.roofs[0], &given(p, material, snow)).unwrap()
}

fn near(got: f64, want: f64, off: f64, what: &str) {
    assert!(
        (got - want).abs() <= off * want.abs().max(1e-9),
        "{what}: {got} for {want}"
    );
}

fn of(f: &RoofFrame, kind: PartKind) -> Vec<&Part> {
    f.parts.iter().filter(|p| p.kind == kind).collect()
}

/// The covering, its battens and the members come down to the concrete, no more and no less;
/// with the snow as it falls, or the men, at least that.
fn comes_down_whole(p: &Project, f: &RoofFrame, covering: f64, what: &str) {
    let m = measure(&slopes_of(&p.arch.roofs[0]));
    let borne = |k: PartKind| k != PartKind::Plate;
    let own: f64 = f.parts.iter().filter(|x| borne(x.kind)).map(|x| x.kg).sum();
    let want = m.area_mm2 / 1e6 * covering + own * G / 1000.0;
    let got: f64 = f.feet.iter().map(|x| x.weight_kn).sum();
    // The boards are weighed with what their ends are cut off.
    near(got, want, 0.03, &format!("{what}: the weight"));
    let least = f
        .loads
        .snow_kpa
        .min(f.loads.snow_edge_kpa.unwrap_or(f64::MAX));
    let more = least.max(f.loads.repair_kpa) * m.plan_mm2 / 1e6;
    let most: f64 = f.feet.iter().map(|x| x.most_kn).sum();
    assert!(
        most >= 0.98 * (want + more),
        "{what}: {most} of {want} + {more}"
    );
}

/// A shed over a span of 4 m: each of its rafters is a beam on two supports.
#[test]
fn a_rafter_of_a_shed_is_a_simple_beam() {
    let p = house(
        &[0, 6000],
        &[0, 4000],
        roof(RoofKind::Shed, 6000, 4000, 0, 0.25, None),
    );
    let f = framed(&p, RafterKind::Timber, 1.5);
    // The beam under the high wall stays at the top of the storey: a purlin on posts over it.
    assert_eq!(f.spacing_mm, 600);
    assert!(!of(&f, PartKind::Purlin).is_empty());
    let all = of(&f, PartKind::Rafter);
    let last = of(&f, PartKind::Edge);
    let count: u32 = all.iter().chain(&last).map(|x| x.count).sum();
    // Every 600 mm over 6 m, with those at both ends.
    assert_eq!(count, 11);
    let r = all
        .iter()
        .max_by(|a, b| a.m_knm.total_cmp(&b.m_knm))
        .unwrap();
    // By the metre of its plan: the covering and itself by the slope, the snow by the plan.
    let long = (1.0f64 + 0.0625).sqrt();
    let own = r.made.b_mm * r.made.h_mm * f64::from(r.made.n) * 1e-6 * 500.0 * G / 1000.0;
    let dead = 1.2 * (COVERING + BATTENS);
    let q = 0.6 * (dead * long + 1.4 * 1.5) + 1.1 * own * long;
    // And the wind that comes with the snow, nine tenths of it, across the slope: 0.187 on one
    // of 14 degrees far from its edges and 0.2 from inside (SP 20, table V.3a).
    let wind = 0.6 * 0.387 * 0.9 * 1.4 * f.loads.wind_kpa * long * long;
    let m = (q + wind) * 16.0 / 8.0;
    near(r.m_knm, m, 0.01, "its moment");
    near(r.v_kn, (q + wind) * 2.0 / long, 0.03, "its shear");
    // Of a board 50 mm thick: 19.5 MPa, two thirds of it under snow (SP 64, tables 3 and 4).
    let w = r.made.b_mm * f64::from(r.made.n) * r.made.h_mm * r.made.h_mm / 6.0;
    let bends = m * 1e6 / w / (19.5 * 0.66);
    match r.why {
        Why::Bend => near(r.used, bends, 0.03, "its strength"),
        _ => assert!(r.used >= 0.97 * bends, "{} for {bends}", r.used),
    }
    // A batten under a man in the middle of its bay, 0.07 g l^2 + 0.207 P l, bends both ways on
    // the slope: 19.5 MPa, four fifths of it for so short a load.
    let b = of(&f, PartKind::Batten)[0];
    let g = (1.2 * COVERING + 1.1 * BATTENS) * 0.34;
    let m = 0.07 * g * 0.36 + 0.207 * 1.2 * 0.6;
    let both = (1.0 + 0.25) / long;
    let bends = m * 1e6 * both / (50.0 * 50.0 * 50.0 / 6.0) / (19.5 * 0.8);
    assert_eq!((b.made.b_mm, b.made.h_mm, b.why), (50.0, 50.0, Why::Bend));
    near(b.used, bends, 0.01, "a batten");
    comes_down_whole(&p, &f, COVERING, "a shed");
}

/// A batten over a rafter in the wind and under the snow. The wind along the ridge lifts the
/// edge of a gable of 31 degrees the most: 1.4 of its pressure (SP 20, table V.3b), half as much
/// again where it is a gust on less than a square metre. The last rafter bears 300 mm of the
/// house, with 0.2 from inside, and by the lever over the one before it 900 mm of the eaves, under
/// which the wall turns 0.8 of the wind upwards.
#[test]
fn battens_stay_in_the_wind() {
    let r = roof(RoofKind::Gable, 9000, 8000, 600, 0.6, None);
    let p = house(&[0, 4500, 9000], &[0, 4000, 8000], r);
    let (cos, sin) = (1.0 / 1.36f64.sqrt(), 0.6 / 1.36f64.sqrt());
    let of = |g: &Given| {
        let f = frame(&p, &p.arch.roofs[0], g).unwrap();
        let j = f.joints.iter().find(|j| j.kind == JointKind::Batten);
        (j.unwrap().clone(), f.loads.wind_kpa, f.spacing_mm)
    };
    let mut g = given(&p, RafterKind::Timber, 1.0);
    let (j, wind, apart) = of(&g);
    assert_eq!(apart, 600);
    // Sixteen pairs of rafters of 5.36 m, a batten every 340 mm; at both ends of both slopes the
    // 17 boards that carry the eaves of the gable lie in their places.
    assert_eq!(j.count, 2 * 16 * 16 - 4 * 17);
    let on = 0.34 * 0.6;
    let light = 12.0 * G / 1000.0;
    let lifts = 1.4 + 0.25 * 0.2 + 0.75 * 0.8;
    let pull = |wind: f64| (lifts * 1.5 * 1.4 * wind - 0.9 * light * cos) * on;
    near(j.pull_kn, pull(wind), 0.03, "a batten in the wind");
    let snow = g.snow.iter().flatten().copied().fold(0.0, f64::max);
    let slide = (1.2 * (COVERING + BATTENS) + 1.4 * snow * cos) * sin * on;
    near(j.shear_kn, slide, 0.03, "a batten under the snow");
    // A nail of 100 mm through 50 mm holds by 42 mm of its length, two of them do: 0.45 MPa of
    // its surface, four fifths of it in the wind (SP 64, 8.24, 8.29).
    let nail = 0.45 * 0.8 * std::f64::consts::PI * 4.0 * 42.0 / 1000.0;
    let two = Fix::Nails {
        n: 2,
        d_mm: 4.0,
        l_mm: 100.0,
    };
    assert_eq!(j.held, [two]);
    near(j.used, pull(wind) / (2.0 * nail), 0.03, "two nails");
    // Where it blows twice as hard screws hold.
    g.place.wind_kpa = 0.85;
    let (j, wind, _) = of(&g);
    let screw = 1.5 * 0.8 * std::f64::consts::PI * 5.0 * 48.0 / 1000.0;
    assert!(
        matches!(j.held[..], [Fix::Screws { n: 1, .. }]),
        "{:?}",
        j.held
    );
    near(j.used, pull(wind) / screw, 0.03, "a screw");
    let (j, ..) = of(&given(&p, RafterKind::Steel, 0.0));
    assert!(matches!(j.held[..], [Fix::Weld { .. }]), "{:?}", j.held);
}

/// Over a terrace the roof goes on to its columns: the same frame as over a house with walls
/// there.
#[test]
fn a_roof_goes_on_over_a_terrace() {
    let r = roof(RoofKind::Gable, 9000, 8000, 600, 0.6, None);
    let mut p = house(&[0, 4500, 9000], &[0, 2500, 8000], r);
    let whole = framed(&p, RafterKind::Timber, 1.0);
    for w in &mut p.arch.walls {
        for q in [&mut w.a, &mut w.b] {
            q.1 .0 = q.1 .0.max(2500);
        }
    }
    let f = framed(&p, RafterKind::Timber, 1.0);
    assert_eq!((f.members, f.joints), (whole.members, whole.joints));
}

/// A hip bends on the line where its slopes do; it is cut there and joined, and is one hip all
/// the same.
#[test]
fn a_hip_bends_where_its_slopes_do() {
    let edge = Some((0.36, 1000));
    let p = house(
        &[0, 4500, 9000],
        &[0, 4000, 8000],
        roof(RoofKind::Hip, 9000, 8000, 400, 0.6, edge),
    );
    for material in [RafterKind::Timber, RafterKind::Steel] {
        let mut g = given(&p, material, 1.0);
        g.spacing_mm = Some(600);
        let f = frame(&p, &p.arch.roofs[0], &g).unwrap();
        let joint = |of| {
            let mut all = f.joints.iter();
            all.find(|j| (j.kind, j.of) == (JointKind::Break, Some(of)))
        };
        assert_eq!(
            joint(PartKind::Hip).map(|j| j.count),
            Some(4),
            "{material:?}"
        );
        assert!(joint(PartKind::Rafter).is_some());
        let pieces: u32 = of(&f, PartKind::Hip).iter().map(|x| x.count).sum();
        assert_eq!(
            (pieces, f.summary.hips.as_ref().map(|h| h.count)),
            (8, Some(4))
        );
        // 1000 mm of the ridge with two rafters on each side, clear of its ends, where the hips
        // meet; and six jacks on both sides of every corner.
        assert_eq!(f.summary.rafters.count, 2 * 2 + 6 * 8);
        comes_down_whole(&p, &f, COVERING, "a hip that bends");
        // Where it is drawn both of its pieces are told by their marks.
        let marks: Vec<&str> = of(&f, PartKind::Hip).iter().map(|x| &*x.mark).collect();
        assert_eq!(marks.len(), 2, "{marks:?}");
        let sheets = sikkatu_docs::rafters::papers(&p, &f).unwrap();
        let mut drawn = sheets.iter().filter(|s| s.0.contains("_joints"));
        let bends = "\u{41f}\u{435}\u{440}\u{435}\u{43b}\u{43e}\u{43c} \u{441}\u{43a}\u{430}\u{442}\u{430}: \u{43d}\u{430}\u{43a}";
        let both = |(_, dxf): &(String, Vec<u8>)| {
            let all = sikkatu_docs::legible::texts(dxf);
            let told = |m: &str| all.iter().any(|t| t.split(' ').any(|w| w == m));
            all.iter().any(|t| t.starts_with(bends)) && marks.iter().all(|m| told(m))
        };
        assert!(drawn.any(both), "{material:?} {marks:?}");
    }
}

/// Two rafters that lean on each other push their feet apart: by no more than they would on
/// feet that hold, `q L^2 / 8 f`, as nails give way.
#[test]
fn rafters_that_lean_push_at_the_walls() {
    let p = house(
        &[0, 6000],
        &[0, 5000],
        roof(RoofKind::Gable, 6000, 5000, 0, 0.7, None),
    );
    let f = framed(&p, RafterKind::Timber, 1.0);
    assert!(of(&f, PartKind::Post).is_empty(), "nothing to stand on");
    let eaves = f
        .joints
        .iter()
        .find(|j| j.kind == JointKind::Eaves)
        .unwrap();
    let r = of(&f, PartKind::Rafter)[0];
    let long = (1.0f64 + 0.49).sqrt();
    let own = r.made.b_mm * r.made.h_mm * f64::from(r.made.n) * 1e-6 * 500.0 * G / 1000.0;
    // Steeper than 30 degrees it bears a little less snow, and the wind presses on one side.
    let dead = 1.2 * (COVERING + BATTENS);
    let q = 0.6 * (dead * long + 1.4 * 1.25) + 1.1 * own * long;
    let held = q * 25.0 / 8.0 / (0.7 * 2.5) + 0.6 * 1.4 * f.loads.wind_kpa * 1.75;
    assert!(
        eaves.shear_kn > 0.3 && eaves.shear_kn < held,
        "{} of {held}",
        eaves.shear_kn
    );
    comes_down_whole(&p, &f, COVERING, "a gable");
}

/// The same from every side: a pyramid stands evenly on its four walls and its corners.
#[test]
fn a_pyramid_stands_evenly() {
    let p = house(
        &[0, 7000],
        &[0, 7000],
        roof(RoofKind::Hip, 7000, 7000, 400, 0.5, None),
    );
    let f = framed(&p, RafterKind::Timber, 1.0);
    comes_down_whole(&p, &f, COVERING, "a pyramid");
    let at: BTreeMap<[i64; 2], f64> = f
        .feet
        .iter()
        .map(|x| ([x.at[0], x.at[1]], x.weight_kn))
        .collect();
    for ([x, y], kn) in &at {
        for turned in [[7000 - x, *y], [*x, 7000 - y], [*y, *x]] {
            let other = at
                .get(&turned)
                .unwrap_or_else(|| panic!("nothing at {turned:?}"));
            assert!(
                (other - kn).abs() <= 0.03 + 0.02 * kn.abs(),
                "{turned:?}: {other} for {kn}"
            );
        }
    }
    let hips: u32 = of(&f, PartKind::Hip).iter().map(|x| x.count).sum();
    assert_eq!(hips, 4);
    // A hip is no lower than the rafters that end on it.
    let high = |k| of(&f, k)[0].made.h_mm;
    assert!(high(PartKind::Hip) >= high(PartKind::Jack));
}

/// A member lies where it is said to: the underside of a rafter over the line of its slope as
/// far as all of them are lifted, a post from the concrete to what it bears.
fn lies_in_the_roof(p: &Project, f: &RoofFrame, what: &str) {
    let slopes = slopes_of(&p.arch.roofs[0]);
    // A jack that ends within a tenth of a metre past the break goes straight there.
    let tan = |s: &Slope| (s.rise[0] * s.rise[0] + s.rise[1] * s.rise[1]).sqrt();
    let (low, high) = slopes
        .iter()
        .map(tan)
        .fold((f64::MAX, 0.0), |(a, b), t| (t.min(a), t.max(b)));
    let straight = 4.0 + 100.0 * (high - low);
    let kind = |mark: &str| f.parts.iter().find(|x| x.mark == mark).unwrap().kind;
    // The heights of the slopes over a place, on its edges too.
    let z = |x: f64, y: f64| -> Vec<f64> {
        let on = |s: &&Slope| {
            let ring = s.ring();
            (0..ring.len()).all(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]) >= -3.0 * 20_000.0
            })
        };
        slopes.iter().filter(on).map(|s| s.z(x, y)).collect()
    };
    let mut lowest: BTreeMap<[i64; 2], i64> = BTreeMap::new();
    for m in &f.members {
        assert!(m.b[2] >= m.a[2], "{what}: {m:?}");
        match kind(&m.mark) {
            PartKind::Rafter | PartKind::Edge | PartKind::Jack => {
                for q in [m.a, m.b] {
                    let over = z(q[0] as f64, q[1] as f64);
                    let far = |z: &f64| (z + f.lift_mm as f64 - q[2] as f64).abs();
                    let off = over.iter().map(far).fold(f64::MAX, f64::min);
                    let jack = kind(&m.mark) == PartKind::Jack;
                    assert!(
                        off <= if jack { straight } else { 4.0 },
                        "{what}: {} is {off} mm out of its slope",
                        m.mark
                    );
                }
            }
            PartKind::Post => {
                assert_eq!([m.a[0], m.a[1]], [m.b[0], m.b[1]], "{what}");
                lowest.insert([m.a[0], m.a[1]], m.a[2]);
            }
            _ => {}
        }
    }
    // A post stands on the plate of its shoe.
    let posts = f.feet.iter().filter(|x| x.kind == FootKind::Post);
    for x in posts {
        let low = lowest.get(&[x.at[0], x.at[1]]).map(|z| z - x.at[2]);
        assert!(
            low.is_some_and(|z| (5..=20).contains(&z)),
            "{what}: {x:?} {low:?}"
        );
    }
}

fn enough(f: &RoofFrame, what: &str) {
    for x in &f.parts {
        assert!(x.used <= 1.0, "{what}: {} needs {}", x.mark, x.used);
        let borne = !matches!(x.kind, PartKind::Plate | PartKind::Batten | PartKind::Barge);
        assert!(!borne || x.used > 0.0, "{what}: {} is not used", x.mark);
    }
    for j in &f.joints {
        assert!(j.used <= 1.0, "{what}: {:?} needs {}", j.kind, j.used);
    }
    let most = f.parts.iter().map(|x| x.used);
    let most = most
        .chain(f.joints.iter().map(|j| j.used))
        .fold(0.0, f64::max);
    assert_eq!(f.summary.used, most, "{what}");
}

/// The same numbers from the same seed.
struct Dice(u64);

impl Dice {
    fn next(&mut self, lo: i64, hi: i64) -> i64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        lo + ((self.0 >> 33) as i64) % (hi - lo + 1)
    }
}

/// The lines of a side of a house: walls at both ends, columns no farther apart than 5 m.
fn lines(d: &mut Dice, long: i64) -> Vec<i64> {
    let n = long.div_euclid(5000) + 1;
    let inner = (1..n).map(|i| i * long / n / 100 * 100 + d.next(-6, 6) * 100);
    let mut out = vec![0];
    out.extend(inner);
    out.push(long);
    out
}

/// What the check `rafters` says of a frame: it weighs the roof by itself, takes every member for
/// a simple beam and holds the joints against each other as bodies.
fn another_way(p: &Project, f: &RoofFrame) -> Vec<String> {
    let all = issues(p, f, None).into_iter();
    all.map(|i| i.message).collect()
}

/// How many roofs of all kinds are made up: every kind of them, with a band along the eaves or
/// without, of timber and of steel, under none of the snow and under much of it.
const ROOFS: usize = 96;

/// Puts so much snow on the ground around the house.
fn snowed_in(p: &mut Project, kpa: f64) {
    let said = Snow {
        ground_kpa: Real(kpa),
        region: None,
    };
    let (file, pointer) = ("inputs/snow.json".into(), "/ground_kpa".into());
    p.site.snow = Some(Fact::new(said, Source::File { file, pointer }));
}

/// Whoever cuts a member cuts all of its mark: their level cuts are at the same places, as deep,
/// and so is all else that is cut of their ends.
fn one_cut_a_mark(f: &RoofFrame, what: &str) {
    const NEAR_MM: i64 = 4;
    let mut by: BTreeMap<&str, Vec<i64>> = BTreeMap::new();
    for m in &f.members {
        let seats = m
            .seats
            .iter()
            .flat_map(|s| [s.at_mm, s.long_mm, s.z_mm - m.a[2]]);
        let ends = [m.lean_mm, m.tail_mm].map(Option::unwrap_or_default);
        let askew = i64::from(m.turn_deg.is_some_and(|t| t % 90 != 0));
        let own: Vec<i64> = seats.chain(ends.concat()).chain([askew * 100]).collect();
        let first = by.entry(&m.mark).or_insert_with(|| own.clone());
        let near = |(a, b): (&i64, &i64)| (a - b).abs() <= NEAR_MM;
        let same = first.len() == own.len() && first.iter().zip(&own).all(near);
        assert!(same, "{what}: {} is cut {first:?} and {own:?}", m.mark);
    }
}

/// Works out those of the roofs that are of one kind, each over a house of any size with its
/// columns anywhere: the weight comes down whole, the members lie in their slopes, none needs more
/// than its strength, a mark is cut one way, the check finds nothing, and the sheets, of every
/// third, can be read and list all that they name. Those it finds no frame for are told.
fn any(of: RoofKind) -> Vec<String> {
    let mut d = Dice(917);
    let mut refused = Vec::new();
    for i in 0..ROOFS {
        let (w, deep) = (d.next(50, 160) * 100, d.next(45, 130) * 100);
        let kind = [
            RoofKind::Gable,
            RoofKind::Hip,
            RoofKind::Hip,
            RoofKind::Shed,
        ][i % 4];
        let tan = match kind {
            RoofKind::Shed => d.next(6, 25),
            _ => d.next(27, 90),
        } as f64
            / 100.0;
        let half = if kind == RoofKind::Hip {
            w.min(deep)
        } else {
            deep
        } / 2;
        let band = kind != RoofKind::Shed && i % 3 == 0;
        let edge = band.then(|| (tan * 0.6, half / 300 * 100));
        let r = roof(kind, w, deep, d.next(3, 8) * 100, tan, edge);
        let (xs, ys) = (lines(&mut d, w), lines(&mut d, deep));
        if kind != of {
            continue;
        }
        let mut p = house(&xs, &ys, r);
        let snow = [0.0, 1.0, 1.5, 2.1][(i / 4) % 4];
        snowed_in(&mut p, snow);
        let material = [RafterKind::Timber, RafterKind::Steel][(i / 16) % 2];
        let what = format!("{material:?} {i}: {kind:?} {w}x{deep} {tan} {edge:?} {snow} kPa");
        let g = as_run(&p, material, snow);
        let f = match frame(&p, &p.arch.roofs[0], &g) {
            Ok(f) => f,
            Err(e) => {
                refused.push(format!("{what}: {e:?}"));
                continue;
            }
        };
        if i % 10 == 0 {
            assert_eq!(f, frame(&p, &p.arch.roofs[0], &g).unwrap(), "{what}");
        }
        comes_down_whole(&p, &f, g.covering_kpa, &what);
        lies_in_the_roof(&p, &f, &what);
        enough(&f, &what);
        one_cut_a_mark(&f, &what);
        assert_eq!(another_way(&p, &f), Vec::<String>::new(), "{what}");
        if i / 4 % 3 == 0 {
            let sheets = sikkatu_docs::rafters::papers(&p, &f).unwrap();
            for (name, dxf) in &sheets {
                let faults = sikkatu_docs::legible::faults(dxf);
                assert_eq!(faults, Vec::<String>::new(), "{what}: {name}");
            }
            // The bolts, angles and plates of the joints are all on the lists.
            let missed = sikkatu_docs::rafters::unlisted(&sheets);
            assert_eq!(missed, Vec::<String>::new(), "{what}");
        }
        assert_eq!(f.braces.is_empty(), kind == RoofKind::Hip, "{what}");
    }
    refused
}

#[test]
fn any_gable_gets_its_frame() {
    assert_eq!(any(RoofKind::Gable), Vec::<String>::new());
}

#[test]
fn any_shed_gets_its_frame() {
    assert_eq!(any(RoofKind::Shed), Vec::<String>::new());
}

/// But for some of timber, whose hips would need posts where the house has no columns:
/// `roof.run` takes steel for those.
#[test]
fn any_hip_gets_its_frame() {
    let refused = any(RoofKind::Hip);
    let timber = refused.iter().all(|r| r.starts_with("Timber"));
    assert!(timber && refused.len() <= 4, "{refused:#?}");
}

/// A line of columns under the ridge or beside it, whose beams come up to the roof of a gable
/// and stay at the walls under a hip: wherever they are, what is told can be built.
#[test]
fn concrete_near_the_ridge() {
    for (kind, w, offs) in [
        (RoofKind::Gable, 9000, vec![0, 30, 60, 150, 300]),
        (RoofKind::Hip, 13_500, vec![0, 100]),
    ] {
        for off in offs {
            for (material, snow) in [(RafterKind::Timber, 1.5), (RafterKind::Steel, 1.0)] {
                let r = roof(kind, w, 8000, 600, 0.6, None);
                let mut p = house(&[0, w / 3, 2 * w / 3, w], &[0, 4000 + off, 8000], r);
                snowed_in(&mut p, snow);
                let what = format!("{kind:?} {material:?}, {off} mm from the ridge");
                let g = as_run(&p, material, snow);
                let f = frame(&p, &p.arch.roofs[0], &g).unwrap();
                assert_eq!(another_way(&p, &f), Vec::<String>::new(), "{what}");
                // On that beam, or under the ridge on those that cross it.
                let inside = f.feet.iter().filter(|x| (x.at[1] - 4000).abs() <= off + 40);
                let bears: f64 = inside.map(|x| x.weight_kn).sum();
                // Beside the ridge it takes about half of the roof.
                let all: f64 = f.feet.iter().map(|x| x.weight_kn).sum();
                assert!(bears > 0.25 * all, "{what}: {bears} of {all}");
            }
        }
    }
}

/// A post under a hip is turned with it, askew to its beam: its shoe is another one than that of
/// a post under a purlin, and all that stands on its plate has room there. The check sees one
/// that has not.
#[test]
fn a_post_under_a_hip_has_a_shoe_of_its_own() {
    let r = roof(RoofKind::Hip, 14_500, 11_200, 500, 0.8, None);
    let mut p = house(&[0, 4800, 9700, 14_500], &[0, 3700, 7500, 11_200], r);
    snowed_in(&mut p, 2.1);
    let g = as_run(&p, RafterKind::Timber, 2.1);
    let mut f = frame(&p, &p.arch.roofs[0], &g).unwrap();
    assert_eq!(another_way(&p, &f), Vec::<String>::new());
    let shoes: Vec<(Option<PartKind>, u32, f64)> = f
        .joints
        .iter()
        .filter(|j| j.kind == JointKind::PostFoot)
        .map(|j| match j.held[..] {
            [Fix::Shoe { wide_mm, .. }] => (j.of, j.count, wide_mm),
            _ => panic!("{:?}", j.held),
        })
        .collect();
    let posts = |askew: bool| {
        let all = f.members.iter().filter_map(|m| m.turn_deg);
        all.filter(|t| (t % 90 != 0) == askew).count() as u32
    };
    let side = of(&f, PartKind::Post)[0].made.b_mm;
    assert_eq!(side, 150.0);
    // The corners of a post of 150 mm between two plates of 6 mm are (150 + 12 + 120) / 1.41 =
    // 200 mm apart across the beam, where those plates are 120 mm wide.
    let want = [
        (None, posts(false), 150.0),
        (Some(PartKind::Hip), posts(true), 200.0),
    ];
    assert_eq!(shoes, want);
    let own = |d: &&mut Detail| d.kind == JointKind::PostFoot && d.of == Some(PartKind::Hip);
    let d = f.details.iter_mut().find(own).unwrap();
    let wide = |t: &Thing| {
        let d = [0, 1, 2].map(|i| t.face[1][i] - t.face[0][i]);
        d.iter().map(|v| v * v).sum::<f64>().sqrt().round()
    };
    let plates = d.things.iter().filter(|t| t.what == What::Side);
    assert_eq!(plates.map(wide).collect::<Vec<_>>(), [120.0; 2]);
    // On a plate as wide as that of the others they would stand beyond it.
    let base = d.things.iter_mut().find(|t| t.what == What::Base).unwrap();
    base.face.iter_mut().for_each(|p| p[1] *= 0.75);
    let found = another_way(&p, &f);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("\u{43f}\u{43b}\u{430}\u{441}\u{442}\u{438}\u{43d}\u{430}"));
}

/// Straps in the slopes of a gable: a cross at each end of each slope takes a quarter of the wind
/// on the wall of the gable that its slanted edges get, and of a fiftieth of all the roof bears.
#[test]
fn straps_hold_a_gable_upright() {
    let r = roof(RoofKind::Gable, 9000, 8000, 600, 0.6, None);
    let p = house(&[0, 4500, 9000], &[0, 4000, 8000], r);
    let f = framed(&p, RafterKind::Timber, 1.0);
    // The wall is 8 m wide and 2.4 m high; its edges are nearer to what is over a line half-way
    // to them: 9.33 of 17.33 m of what is around it.
    let slope = 4.0 * 1.36f64.sqrt();
    let part = 2.0 * slope / (2.0 * slope + 8.0);
    let wind = 1.3 * 1.4 * f.loads.wind_kpa * 9.6 * part;
    let leans: f64 = 0.02 * f.feet.iter().map(|x| x.most_kn).sum::<f64>();
    // Rafters every 600 mm: a cross over seven bays is the nearest to half of a right angle.
    let long = (4.2f64 * 4.2 + slope * slope).sqrt();
    let want = (wind + leans) / 4.0 * long / 4.2;
    let j = f
        .joints
        .iter()
        .find(|j| j.kind == JointKind::Brace)
        .unwrap();
    near(j.pull_kn, want, 0.01, "a strap");
    assert_eq!((f.braces.len(), j.count), (8, 16));
    // Nails of 4 x 40 mm through steel, 640 N each, in two rows.
    let [Fix::Nails { n, d_mm, l_mm }] = j.held[..] else {
        panic!("{:?}", j.held)
    };
    assert_eq!((n % 2, d_mm, l_mm), (0, 4.0, 40.0));
    near(j.used, want / 0.64 / f64::from(n), 0.01, "its nails");
}

/// What the user says of the spacing stays; without that the rafters stand closer where the
/// usual spacing is not enough; more snow takes no less timber.
#[test]
fn the_spacing_is_the_users_or_what_is_enough() {
    let p = house(
        &[0, 4500, 9000],
        &[0, 4500, 9000],
        roof(RoofKind::Hip, 9000, 9000, 500, 0.6, None),
    );
    let mut g = given(&p, RafterKind::Timber, 1.0);
    g.spacing_mm = Some(450);
    let r = &p.arch.roofs[0];
    let f = frame(&p, r, &g).unwrap();
    assert_eq!(f.spacing_mm, 450);
    let [none, much] = [0.0, 2.1].map(|q| framed(&p, RafterKind::Timber, q));
    assert!(none.spacing_mm >= much.spacing_mm);
    assert!(none.summary.kg < much.summary.kg);
    // Steel of the same roof is lighter by the piece and stands farther apart.
    let steel = framed(&p, RafterKind::Steel, 1.0);
    assert!(steel.spacing_mm > f.spacing_mm && steel.summary.pieces < f.summary.pieces);
    assert!(of(&steel, PartKind::Plate).is_empty() && steel.summary.m3.is_none());
}

#[test]
fn a_roof_it_cannot_hold_is_refused() {
    let r = roof(RoofKind::Gable, 6000, 5000, 400, 0.5, None);
    let p = house(&[0, 6000], &[0, 5000], r.clone());
    let g = given(&p, RafterKind::Timber, 1.0);
    let no = |r: &Roof, g: &Given| frame(&p, r, g).unwrap_err();
    let mut flat = r.clone();
    flat.kind = RoofKind::Flat;
    assert_eq!(no(&flat, &g), Refused::Shape);
    // Snow for a roof of other planes.
    let mut other = g.clone();
    other.snow = vec![vec![1.0; 3]];
    assert_eq!(no(&r, &other), Refused::Shape);
    // Half a metre of water.
    let mut deep = g.clone();
    deep.snow = vec![vec![50.0; 2]];
    assert!(matches!(
        no(&r, &deep),
        Refused::Weak(_) | Refused::Joint(_)
    ));
    // One that goes farther on one side than on the other.
    let mut aside = r;
    for q in &mut aside.planes[0].points {
        if q.0 .0 < 0 {
            q.0 .0 -= 500;
        }
    }
    assert_eq!(no(&aside, &g), Refused::Shape);
}
