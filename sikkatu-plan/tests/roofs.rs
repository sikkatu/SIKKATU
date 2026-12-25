// SPDX-License-Identifier: AGPL-3.0-or-later
//! The roofs of PR 5.7: the four worked out by hand (`tests/roof/`), what holds of a gable
//! and of a hip over any rectangle, and where their eaves stop.
//!
//! - `roof_hand_cases`: rf01, rf02 and rf04 as the generator shapes them, rf03 (an outline
//!   the generator does not roof yet) from its planes: areas, ridges, hips, valleys, eaves,
//!   the rise and the weight.
//! - `a_roof_covers_its_rectangle_once`: random rectangles, slopes and overhangs. The
//!   planes cover the outline of the roof with no gap and no overlap; the area is that of
//!   the plan by the cosine; whatever is no eaves, no rake and no top edge is shared by two
//!   planes; the corners rounded to whole millimetres stay on their planes.
//! - `the_walls_rise_to_the_slopes`: the outside walls of the highest storey end at the
//!   underside all along, with no gap and nothing through the roof.
//! - The eaves: short of the boundary, out of the setback, over the windows.
//! - The way of the ridge: along the long side; over a square by the eaves, then by the sun.

use proptest::prelude::*;
use sikkatu_geom::ortho::Rect;
use sikkatu_model::catalog::roof_rules;
use sikkatu_model::roof::{edges, measure, slopes_of, EdgeKind, Slope};
use sikkatu_model::units::{Deg, Mm};
use sikkatu_model::{
    EavesWish, EdgeWish, Fact, Level, LvlId, Opening, OpeningKind, OpnId, OtpId, Project, RoofEdge,
    RoofKind, RoofWish, RoofWishKind, Source, Timestamp, Title, Uuid, WalId, Wall, WtpId, Xy,
};
use sikkatu_plan::roof::{place, Built, Overhang, Pitch, Shape};

fn rf(name: &str) -> serde_json::Value {
    let path = format!("{}/../tests/roof/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The planes of rf03, drawn by hand in the order of the sides of its contour.
fn rf03_planes(tan: f64) -> Vec<Slope> {
    let r = [
        (0, 0),
        (10000, 0),
        (10000, 5000),
        (5000, 5000),
        (5000, 10000),
        (0, 10000),
    ];
    // The corner where the ridges meet and their far ends.
    let (c, e, n) = ((2500, 2500), (7500, 2500), (2500, 7500));
    let rings = [
        vec![r[0], r[1], e, c],
        vec![r[1], r[2], e],
        vec![r[2], r[3], c, e],
        vec![r[3], r[4], n, c],
        vec![r[4], r[5], n],
        vec![r[5], r[0], c, n],
    ];
    let up = |q: &(i64, i64)| {
        let z = if [c, e, n].contains(q) {
            2500.0 * tan
        } else {
            0.0
        };
        [q.0 as f64, q.1 as f64, z]
    };
    let slope = |ring: Vec<(i64, i64)>| Slope::new(ring.iter().map(up).collect()).unwrap();
    rings.into_iter().map(slope).collect()
}

#[test]
fn roof_hand_cases() {
    for name in ["rf01", "rf02", "rf03", "rf04", "rf05", "rf06"] {
        let v = rf(name);
        let n = |key: &str| v[key].as_f64().unwrap();
        let contour: Vec<(i64, i64)> = v["contour_mm"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| (q[0].as_i64().unwrap(), q[1].as_i64().unwrap()))
            .collect();
        let fp = Rect::new(0, 0, contour[2].0, contour[2].1);
        let (o, deg) = (n("overhang_mm") as i64, n("slope_deg"));
        let along_x = v["ridge_axis"] != "y";
        let edge = v.get("edge").map(|e| RoofEdge {
            slope_deg: Deg(e["slope_deg"].as_f64().unwrap()),
            depth_mm: Mm(e["depth_mm"].as_i64().unwrap()),
        });
        let pitch = Pitch::of(deg, edge);
        let around = Overhang { eaves: o, rake: o };
        let slopes = match (v["kind"].as_str().unwrap(), contour.len()) {
            ("gable", 4) => Shape::gable(&fp, around, pitch, along_x).exact(),
            ("hip", 4) => Shape::hip(&fp, o, pitch).exact(),
            ("shed", 4) => Shape::shed(&fp, o, pitch, along_x, true).exact(),
            _ => rf03_planes(libm::tan(deg / 180.0 * core::f64::consts::PI)),
        };
        let m = measure(&slopes);
        let want = |key: &str| v["expected"][key].as_f64().unwrap();
        let near = |have: f64, key: &str| {
            assert!(
                (have - want(key)).abs() <= 1.0,
                "{name} {key}: {have}, by hand {}",
                want(key)
            );
        };
        near(m.area_mm2, "area_mm2");
        near(m.ridge_mm, "ridge_mm");
        near(m.hip_mm, "hip_mm");
        near(m.valley_mm, "valley_mm");
        near(m.eaves_mm, "eave_mm");
        let broken = v["expected"]
            .get("break_mm")
            .map_or(0.0, |b| b.as_f64().unwrap());
        assert!((m.break_mm - broken).abs() <= 1.0, "{name}: {}", m.break_mm);
        near(m.high_mm - m.low_mm, "rise_mm");
        let each = v["expected"]["slopes_mm2"].as_array().unwrap();
        assert_eq!(slopes.len(), each.len(), "{name}");
        for (s, hand) in slopes.iter().zip(each) {
            let hand = hand.as_f64().unwrap();
            let have = s.area_mm2();
            assert!((have - hand).abs() <= 1.0, "{name}: {have}, by hand {hand}");
        }
        let weight = m.area_mm2 / 1e6 * n("roof_weight_kN_m2");
        assert!((weight - want("lc3_kN")).abs() <= 1e-3, "{name}: {weight}");
    }
}

/// Whether the plane `s` lies over a point: on the left of every side of its outline.
fn holds(s: &Slope, x: f64, y: f64) -> bool {
    let ring = s.ring();
    (0..ring.len()).all(|i| {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        dx * (y - a[1]) - dy * (x - a[0]) >= -len
    })
}

fn kinds() -> impl Strategy<Value = RoofKind> {
    prop_oneof![
        Just(RoofKind::Gable),
        Just(RoofKind::Hip),
        Just(RoofKind::Shed)
    ]
}

fn cell() -> impl Strategy<Value = (i64, i64, i64, i64)> {
    // Corners off the lattice too: the axes of a plan drawn by its owner stand anywhere.
    (
        -20_000i64..20_000,
        -20_000i64..20_000,
        2_000i64..25_000,
        2_000i64..25_000,
    )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn a_roof_covers_its_rectangle_once(
        (x, y, w, d) in cell(),
        kind in kinds(),
        eaves in 100i64..1_200,
        rake in 100i64..1_200,
        deg in 3u32..=60,
        band in prop::option::of((3u32..=60, 0.0f64..0.9)),
        turned in any::<bool>(),
    ) {
        let fp = Rect::new(x, y, x + w, y + d);
        let deg = f64::from(deg);
        // Another slope up to a line inside the walls, short of the top.
        let run = match (kind, turned) {
            (RoofKind::Hip, _) => w.min(d) / 2,
            (RoofKind::Gable, true) => d / 2,
            (RoofKind::Gable, false) => w / 2,
            (_, true) => d,
            (_, false) => w,
        };
        let edge = band.map(|(deg, share)| RoofEdge {
            slope_deg: Deg(f64::from(deg)),
            depth_mm: Mm((share * run as f64) as i64),
        });
        let pitch = Pitch::of(deg, edge);
        let (shape, outline) = match kind {
            RoofKind::Gable => {
                let o = Overhang { eaves, rake };
                let (ox, oy) = if turned { (rake, eaves) } else { (eaves, rake) };
                let r = Rect::new(fp.x0 - ox, fp.y0 - oy, fp.x1 + ox, fp.y1 + oy);
                (Shape::gable(&fp, o, pitch, turned), r)
            }
            RoofKind::Hip => (Shape::hip(&fp, eaves, pitch), fp.grow(eaves)),
            _ => (Shape::shed(&fp, eaves, pitch, turned, w > d), fp.grow(eaves)),
        };
        let slopes = shape.exact();
        let m = measure(&slopes);
        // Once: the areas add up to that of the outline, and every plane lies in it.
        prop_assert!((m.plan_mm2 - outline.area() as f64).abs() < 1.0);
        let within = |q: &[f64; 3]| {
            (outline.x0 as f64..=outline.x1 as f64).contains(&q[0])
                && (outline.y0 as f64..=outline.y1 as f64).contains(&q[1])
        };
        prop_assert!(slopes.iter().all(|s| s.ring().iter().all(within)));
        // An odd millimetre leaves the slopes of a hip a hair apart.
        let cos = libm::cos(deg / 180.0 * core::f64::consts::PI);
        let share = m.area_mm2 * cos / m.plan_mm2;
        prop_assert!(edge.is_some() || (share - 1.0).abs() < 1e-3, "{share}");
        // Where one plane ends another begins, but at the outline.
        let all = edges(&slopes);
        let round: f64 = all
            .iter()
            .filter(|e| e.with.is_none())
            .map(|e| {
                let (dx, dy) = (e.b[0] - e.a[0], e.b[1] - e.a[1]);
                (dx * dx + dy * dy).sqrt()
            })
            .sum();
        let want = 2.0 * (outline.width() + outline.height()) as f64;
        prop_assert!((round - want).abs() < 8.0, "{round} of {want}: {all:?}");
        prop_assert_eq!(m.valley_mm, 0.0);
        // Every slope and every hip in two parts where the slopes change on their way.
        let parts = if edge.is_some() { 2 } else { 1 };
        let hips = all.iter().filter(|e| e.kind == EdgeKind::Hip).count();
        prop_assert_eq!(hips, if kind == RoofKind::Hip { 4 * parts } else { 0 });
        prop_assert_eq!(slopes.len(), parts * match kind {
            RoofKind::Hip => 4,
            RoofKind::Gable => 2,
            _ => 1,
        });
        // The line between them runs all along the eaves, so far inside.
        let along = match (&edge, kind) {
            (Some(e), _) if e.slope_deg.0 == deg => 0.0,
            (None, _) => 0.0,
            (Some(e), RoofKind::Hip) => {
                let inside = fp.grow(-e.depth_mm.0);
                2.0 * (inside.width() + inside.height()) as f64
            }
            _ => m.eaves_mm,
        };
        prop_assert!((m.break_mm - along).abs() < 8.0, "{} of {along}", m.break_mm);
    }

    #[test]
    fn the_walls_rise_to_the_slopes(
        w in 40i64..=200,
        d in 40i64..=200,
        kind in kinds(),
        deg in prop::option::of(5u32..=50),
        band in prop::option::of((prop::option::of(5u32..=50), prop::option::of(5i64..40))),
        parts in 1usize..4,
    ) {
        let p = house(w * 100, d * 100, 5_000, parts);
        let mut p = wish(p, kind, deg.map(f64::from));
        p.brief.roof.as_mut().unwrap().value.edge = band.map(|(deg, width)| EdgeWish {
            slope_deg: deg.map(|d| Deg(f64::from(d))),
            width_mm: width.map(|w| Mm(w * 100)),
        });
        let built = place(&p, &Rect::new(0, 0, w * 100, d * 100)).unwrap();
        prop_assert_eq!(built.roof.kind, kind);
        let mut walls = p.arch.walls.clone();
        built.raise(&mut walls);
        let slopes = slopes_of(&built.roof);
        prop_assert_eq!(slopes.len(), built.roof.planes.len());
        for (s, plane) in slopes.iter().zip(&built.roof.planes) {
            for q in &plane.points {
                let off = s.z(q.0 .0 as f64, q.1 .0 as f64) - q.2 .0 as f64;
                prop_assert!(off.abs() <= 1.0, "a corner {off} mm off its plane");
            }
        }
        for wall in &walls {
            let len = wall.length();
            for i in 0..=50 {
                let t = len * f64::from(i) / 50.0;
                let at = |a: Mm, b: Mm| a.0 as f64 + (b.0 - a.0) as f64 * t / len;
                let (x, y) = (at(wall.a.0, wall.b.0), at(wall.a.1, wall.b.1));
                // The underside: the plane that lies over the point.
                let over = slopes.iter().filter(|s| holds(s, x, y));
                let under = over.map(|s| s.z(x, y)).fold(f64::INFINITY, f64::min);
                let gap = under - p.levels[0].elevation_mm.0 as f64 - wall.top_at(t);
                prop_assert!(gap.abs() <= 2.0, "{} at {t}: {gap} mm", wall.id);
            }
        }
    }
}

// ---------------------------------------------------------------- houses

fn said() -> Source {
    Source::User {
        op: std::num::NonZeroU64::new(1).unwrap(),
        quote: "x".into(),
    }
}

/// A house of one storey 3 m high, `w` by `d` by its axes, `yard` from the axes to the
/// boundary on every side; its south and north walls in `parts`, a window in the south one.
fn house(w: i64, d: i64, yard: i64, parts: usize) -> Project {
    let mut p = Project::new(
        Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        Title::parse("roofs").unwrap(),
        Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
    );
    p.site.boundary = Some(Fact::new(
        vec![
            Xy::new(-yard, -yard),
            Xy::new(w + yard, -yard),
            Xy::new(w + yard, d + yard),
            Xy::new(-yard, d + yard),
        ],
        said(),
    ));
    p.levels.push(Level {
        id: LvlId::new(1),
        name: "1".into(),
        elevation_mm: Mm(450),
        height_mm: Mm(3000),
        origin: None,
    });
    let n = parts as i64;
    let mut line = |a: (i64, i64), b: (i64, i64)| {
        let id = WalId::new(p.arch.walls.len() as u64 + 1);
        p.arch.walls.push(Wall {
            id,
            level: LvlId::new(1),
            a: Xy::new(a.0, a.1),
            b: Xy::new(b.0, b.1),
            wall_type: WtpId::new(1),
            height_mm: Mm(3000),
            height_b_mm: None,
            bends: Vec::new(),
            external: true,
            load_bearing: false,
            origin: None,
        });
    };
    for i in 0..n {
        line((w * i / n, 0), (w * (i + 1) / n, 0));
        line((w * (i + 1) / n, d), (w * i / n, d));
    }
    line((w, 0), (w, d));
    line((0, d), (0, 0));
    p.arch.openings.push(Opening {
        id: OpnId::new(1),
        host: WalId::new(1),
        kind: OpeningKind::Window,
        offset_mm: Mm(500),
        width_mm: Mm(900),
        sill_mm: Mm(900),
        head_mm: Mm(2100),
        opening_type: OtpId::new(1),
        swing: None,
        origin: None,
    });
    p
}

fn wish(mut p: Project, kind: RoofKind, deg: Option<f64>) -> Project {
    let kind = match kind {
        RoofKind::Flat => RoofWishKind::Flat,
        RoofKind::Shed => RoofWishKind::Shed,
        RoofKind::Gable => RoofWishKind::Gable,
        RoofKind::Hip => RoofWishKind::Hip,
    };
    let mut wish = RoofWish::of(kind);
    wish.slope_deg = deg.map(Deg);
    p.brief.roof = Some(Fact::new(wish, said()));
    p
}

/// The same with what more the user asks of the roof.
fn also(mut p: Project, more: impl Fn(&mut RoofWish)) -> Project {
    more(&mut p.brief.roof.as_mut().unwrap().value);
    p
}

/// The setbacks of a house in Russia, the same on every side.
fn in_russia(mut p: Project, setback: i64) -> Project {
    p.design_settings.country = Some("ru".into());
    p.site.setbacks = Some(Fact::new(vec![Mm(setback); 4], said()));
    p
}

fn roofed(p: &Project, w: i64, d: i64) -> Built {
    place(p, &Rect::new(0, 0, w, d)).unwrap()
}

/// How far the roof goes beyond the axes: to the west, to the south.
fn out(b: &Built) -> (i64, i64) {
    let points = || b.roof.planes.iter().flat_map(|q| &q.points);
    let x = points().map(|q| q.0 .0).min().unwrap();
    let y = points().map(|q| q.1 .0).min().unwrap();
    (-x, -y)
}

/// The eaves of 0.9 m by the axes, shorter near the boundary: at least 0.5 m from it, and at
/// the least with the face of the wall.
#[test]
fn the_eaves_stop_short_of_the_boundary() {
    for (yard, want) in [
        (5_000, 900),
        (1_400, 900),
        (1_390, 850),
        (1_000, 500),
        (500, 100),
    ] {
        for kind in [RoofKind::Gable, RoofKind::Hip] {
            let b = roofed(
                &wish(house(10_000, 8_000, yard, 1), kind, None),
                10_000,
                8_000,
            );
            assert_eq!(out(&b), (want, want), "{kind:?} {yard}");
            assert_eq!(b.roof.overhang_mm, Mm(want));
            let texts = &sikkatu_verify::plan::plan_texts().roof;
            let why = texts.short["boundary"].split("{usual}").last().unwrap();
            assert_eq!(b.said.contains(why), want < 900, "{}", b.said);
        }
        // A shed and a flat roof only keep out of the land of the neighbour, as before.
        let shed = wish(house(10_000, 8_000, yard, 1), RoofKind::Shed, None);
        assert_eq!(
            roofed(&shed, 10_000, 8_000).roof.overhang_mm,
            Mm(yard.min(900))
        );
        let flat = wish(house(10_000, 8_000, yard, 1), RoofKind::Flat, None);
        assert_eq!(
            roofed(&flat, 10_000, 8_000).roof.overhang_mm,
            Mm(yard.min(600))
        );
    }
    // The boundary near one gable only: its rakes are shorter, the eaves are not.
    let mut p = wish(house(10_000, 8_000, 5_000, 1), RoofKind::Gable, None);
    let b = p.site.boundary.as_mut().unwrap();
    b.value[0].0 = Mm(-1_000);
    b.value[3].0 = Mm(-1_000);
    let b = roofed(&p, 10_000, 8_000);
    assert_eq!(out(&b), (500, 900));
    let rake = sikkatu_verify::plan::plan_texts()
        .roof
        .rake
        .replace("{rake}", "0.4");
    assert!(b.said.contains(&rake.replace("0.4", "0,4")), "{}", b.said);
}

/// In Russia the setback is measured from eaves that go more than half a metre beyond the
/// wall, so they do only where the setback is still there past their edge.
#[test]
fn the_eaves_keep_out_of_the_setback() {
    let axes = |setback: i64, yard: i64| {
        let p = wish(house(10_000, 8_000, yard, 1), RoofKind::Hip, None);
        roofed(&in_russia(p, setback), 10_000, 8_000)
            .roof
            .overhang_mm
            .0
    };
    // The wall 3 m from the boundary, the face 0.1 m past the axis.
    assert_eq!(axes(3_000, 3_100), 600);
    assert_eq!(axes(3_000, 3_850), 850);
    assert_eq!(axes(3_000, 3_900), 900);
    // A house that stands in the setback already keeps its half a metre.
    assert_eq!(axes(3_000, 2_000), 600);
    // Elsewhere the wall alone is measured.
    let p = wish(house(10_000, 8_000, 3_100, 1), RoofKind::Hip, None);
    let mut p = in_russia(p, 3_000);
    p.design_settings.country = Some("th".into());
    assert_eq!(roofed(&p, 10_000, 8_000).roof.overhang_mm, Mm(900));
}

/// Steep eaves come down over the windows: they end above them.
#[test]
fn the_eaves_do_not_cover_a_window() {
    let at = |deg: f64| {
        let p = wish(house(10_000, 8_000, 5_000, 1), RoofKind::Hip, Some(deg));
        roofed(&p, 10_000, 8_000).roof.overhang_mm.0
    };
    // 3000 less the head at 2100 less 100: 800 mm of height for the eaves.
    assert_eq!((at(25.0), at(40.0)), (900, 900));
    assert_eq!((at(45.0), at(60.0)), (800, 450));
    // A tall window under the ridge of a gable is in no way of its eaves; in the wall along
    // them it is.
    let tall = |host: u64| {
        let mut p = wish(house(10_000, 8_000, 5_000, 1), RoofKind::Gable, None);
        let o = &mut p.arch.openings[0];
        (o.host, o.head_mm) = (WalId::new(host), Mm(2_700));
        let b = roofed(&p, 10_000, 8_000);
        let texts = &sikkatu_verify::plan::plan_texts().roof;
        let why = texts.short["openings"].split("{usual}").last().unwrap();
        (out(&b), b.said.contains(why))
    };
    assert_eq!(tall(3), ((900, 900), false));
    assert_eq!(tall(1), ((900, 400), true));
}

/// The slope the user asks for in the middle and a gentler one along the edges: two planes to
/// a slope, a hip still at 45 degrees from above, and the numbers told.
#[test]
fn the_edges_may_be_gentler_than_the_middle() {
    let (w, d) = (10_000, 8_000);
    let of = |deg: Option<f64>, edge: EdgeWish| {
        let p = wish(house(w, d, 5_000, 1), RoofKind::Hip, deg);
        roofed(&also(p, |x| x.edge = Some(edge.clone())), w, d)
    };
    // Without a number: ten degrees less, a third of the way to the ridge.
    let own = of(None, EdgeWish::default());
    let edge = own.roof.edge.unwrap();
    assert_eq!((own.roof.slope_deg, edge.slope_deg), (Deg(25.0), Deg(15.0)));
    assert_eq!((own.roof.overhang_mm, edge.depth_mm), (Mm(900), Mm(800)));
    // So gentle a slope that ten degrees less would be too little: half of it.
    let low = of(Some(16.0), EdgeWish::default());
    assert_eq!(low.roof.edge.unwrap().slope_deg, Deg(8.0));

    let said = EdgeWish {
        slope_deg: Some(Deg(20.0)),
        width_mm: Some(Mm(2_000)),
    };
    let b = of(Some(35.0), said);
    let e = b.roof.edge.unwrap();
    assert_eq!((e.slope_deg, e.depth_mm), (Deg(20.0), Mm(1_100)));
    assert_eq!(b.roof.planes.len(), 8);
    let m = measure(&slopes_of(&b.roof));
    // tan 20 = 0.363970, tan 35 = 0.700208: 900 mm down, 1100 up, 2900 more.
    assert_eq!((m.low_mm, m.high_mm), (3_122.0, 5_881.0));
    assert!((m.break_mm - 2.0 * (7_800.0 + 5_800.0)).abs() < 1.0);
    let texts = &sikkatu_verify::plan::plan_texts().roof;
    let told = texts.edge.replace("{edge}", "20").replace("{width}", "2");
    assert!(b.said.contains(&told.replace("{deg}", "35")), "{}", b.said);
    // The covering bears the gentler of the two: no tiles on 20 degrees.
    assert!(b
        .said
        .contains(&texts.covers["sheets"].replace("{deg}", "20")));
    // One slope asked for twice is one slope.
    let same = EdgeWish {
        slope_deg: Some(Deg(30.0)),
        width_mm: None,
    };
    assert_eq!(of(Some(30.0), same).roof.edge, None);
    // The band ends short of the ridge however wide it is asked to be.
    let wide = EdgeWish {
        slope_deg: None,
        width_mm: Some(Mm(9_000)),
    };
    assert_eq!(of(None, wide).roof.edge.unwrap().depth_mm, Mm(3_000));
}

/// Eaves as long as the user wants them, and the sky they leave to a window.
#[test]
fn short_eaves_leave_more_of_the_sky() {
    let (w, d) = (10_000, 8_000);
    let texts = &sikkatu_verify::plan::plan_texts().roof;
    for kind in [RoofKind::Hip, RoofKind::Gable, RoofKind::Shed] {
        let of = |f: &dyn Fn(&mut RoofWish)| {
            roofed(
                &also(wish(house(w, d, 5_000, 1), kind, Some(25.0)), f),
                w,
                d,
            )
        };
        let short = of(&|x| x.eaves = Some(EavesWish::Short));
        assert_eq!(short.roof.overhang_mm, Mm(500));
        // 3000 - 500 * 0.4663 - 1600 up, 400 out: 71 degrees; 980 up and 800 out before.
        let sky = texts.sky.replace("{sky}", "71").replace("{was}", "51");
        assert!(short.said.contains(&sky), "{}", short.said);
        let long = of(&|x| x.eaves = Some(EavesWish::Long));
        assert_eq!(long.roof.overhang_mm, Mm(1_300));
        // From the face of the wall, 0.1 m out of its axis.
        let named = of(&|x| x.overhang_mm = Some(Mm(1_200)));
        assert_eq!(named.roof.overhang_mm, Mm(1_300));
        // Nobody asked: nobody is told.
        let usual = of(&|_| ());
        let told = texts.sky.split("{sky}").next().unwrap();
        assert!(!usual.said.contains(told), "{}", usual.said);
    }
}

/// A roof no higher than the user wants it: a slope he has not named goes down for it.
#[test]
fn a_roof_no_higher_than_asked() {
    let (w, d) = (10_000, 8_000);
    let of = |deg: Option<f64>, top: i64| {
        let p = wish(house(w, d, 5_000, 1), RoofKind::Hip, deg);
        roofed(&also(p, |x| x.top_mm = Some(Mm(top))), w, d)
    };
    let texts = &sikkatu_verify::plan::plan_texts().roof;
    // 3000 + 4000 t + 250 / cos: 5141 at 25 degrees, 4803 at 21, 4722 at 20.
    assert_eq!(of(None, 5_200).roof.slope_deg, Deg(25.0));
    let kept = of(None, 4_800);
    assert_eq!(kept.roof.slope_deg, Deg(20.0));
    let told = |t: &str| t.split(['{', ':']).next().unwrap().to_string();
    assert!(kept.said.contains(&told(&texts.top_kept)), "{}", kept.said);
    // His own slope stays, and he is told how high the roof is.
    let named = of(Some(25.0), 4_800);
    assert_eq!(named.roof.slope_deg, Deg(25.0));
    assert!(
        named.said.contains(&told(&texts.top_over)),
        "{}",
        named.said
    );
    // No lower than a sheet may lie.
    assert_eq!(of(None, 3_000).roof.slope_deg, Deg(12.0));
}

/// The roof over an L drawn by its owner is flat for now and ends at the boundary too.
#[test]
fn a_flat_roof_over_an_l_ends_at_the_boundary() {
    let ring = [
        (0, 0),
        (10_000, 0),
        (10_000, 4_000),
        (5_000, 4_000),
        (5_000, 8_000),
        (0, 8_000),
    ];
    let outline = ring.map(|(x, y)| Xy::new(x, y));
    for (yard, want) in [(5_000, 600), (600, 600), (590, 550), (300, 300), (50, 100)] {
        let p = wish(house(10_000, 8_000, yard, 1), RoofKind::Gable, None);
        let b = sikkatu_plan::roof::place_outline(&p, &outline).unwrap();
        assert_eq!(
            (b.roof.kind, b.roof.overhang_mm),
            (RoofKind::Flat, Mm(want)),
            "{yard}"
        );
        assert_eq!((out(&b), b.pitched_later), ((want, want), true));
        assert_eq!(b.roof.planes[0].points.len(), 6);
    }
}

/// The ridge runs along the long side; over a house nearly square the way that leaves the
/// longer eaves, then the way nearest to east and west.
#[test]
fn the_ridge_runs_along_the_house() {
    let along = |p: &Project, w: i64, d: i64| {
        let b = roofed(p, w, d);
        let all = edges(&slopes_of(&b.roof));
        let r = all.into_iter().find(|e| e.kind == EdgeKind::Ridge).unwrap();
        if r.a[1] == r.b[1] {
            'x'
        } else {
            'y'
        }
    };
    let gable = |w, d| wish(house(w, d, 5_000, 1), RoofKind::Gable, None);
    assert_eq!(along(&gable(10_000, 8_000), 10_000, 8_000), 'x');
    assert_eq!(along(&gable(8_000, 10_000), 8_000, 10_000), 'y');
    // Nearly square: the long side until something speaks for the other.
    let mut p = gable(10_000, 9_800);
    assert_eq!(along(&p, 10_000, 9_800), 'x');
    p.site.north_angle_deg = Some(Fact::new(Deg(0.0), said()));
    assert_eq!(along(&p, 10_000, 9_800), 'x');
    p.site.north_angle_deg = Some(Fact::new(Deg(90.0), said()));
    assert_eq!(along(&p, 10_000, 9_800), 'y');
    // The boundary a metre from the west wall: eaves there would be short.
    let b = p.site.boundary.as_mut().unwrap();
    b.value[0].0 = Mm(-1_000);
    b.value[3].0 = Mm(-1_000);
    assert_eq!(along(&p, 10_000, 9_800), 'x');
    // Much longer one way: that way, whatever the sun.
    p = gable(12_000, 9_000);
    p.site.north_angle_deg = Some(Fact::new(Deg(90.0), said()));
    assert_eq!(along(&p, 12_000, 9_000), 'x');
}

/// A pyramid over a square; the wall under its middle stays level, a gable bends its wall.
#[test]
fn a_square_has_a_pyramid() {
    let p = wish(house(9_000, 9_000, 5_000, 2), RoofKind::Hip, Some(30.0));
    let b = roofed(&p, 9_000, 9_000);
    assert_eq!(b.roof.planes.len(), 4);
    assert!(b.roof.planes.iter().all(|q| q.points.len() == 3));
    assert!(b.raised.is_empty(), "{:?}", b.raised);
    let peak = 4_500.0 * libm::tan(core::f64::consts::PI / 6.0);
    let top = b.roof.planes[0].points[2].2 .0;
    assert_eq!(top, 3_450 + peak.round() as i64);
    let texts = &sikkatu_verify::plan::plan_texts().roof;
    assert!(
        b.said.starts_with(texts.peak.split(';').next().unwrap()),
        "{}",
        b.said
    );

    // An odd millimetre is no ridge.
    let pitch = Pitch::of(30.0, None);
    let odd = Shape::hip(&Rect::new(0, 0, 9_001, 9_001), 500, pitch).exact();
    assert!(odd.iter().all(|s| s.ring().len() == 3), "{odd:?}");

    let p = wish(house(9_000, 6_000, 5_000, 1), RoofKind::Gable, Some(30.0));
    let b = roofed(&p, 9_000, 6_000);
    let ends: Vec<_> = b.raised.iter().map(|r| r.id.to_string()).collect();
    assert_eq!(ends, ["wal-3", "wal-4"]);
    for r in &b.raised {
        assert_eq!((r.height, r.height_b), (Mm(3_000), None));
        let bend = (3_000, 3_000 + (3_000.0f64 / 3f64.sqrt()).round() as i64);
        let have: Vec<(i64, i64)> = r.bends.iter().map(|q| (q.at_mm.0, q.height_mm.0)).collect();
        assert_eq!(have, [bend]);
    }
    // The slope of the kind without one in the brief, and a slope of nothing is flat.
    let usual = roofed(&wish(p.clone(), RoofKind::Gable, None), 9_000, 6_000);
    assert_eq!(
        usual.roof.slope_deg.0,
        roof_rules().of(RoofKind::Gable).slope_deg
    );
    let flat = roofed(&wish(p, RoofKind::Hip, Some(0.0)), 9_000, 6_000);
    assert_eq!((flat.roof.kind, flat.raised.len()), (RoofKind::Flat, 0));
}
