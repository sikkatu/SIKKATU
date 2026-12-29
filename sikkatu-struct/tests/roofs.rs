// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a gable and a hip roof bring to the frame (PR 5.7), against sums by hand.
//!
//! The rafters of a hip grow shorter to the corner and end on the one along the hip. With `q`
//! the weight of a square metre of the plan, over a wall 6 m long with the corners at its
//! ends the slope brings `9 q`: half to the beam on that wall, a quarter to each hip.

use std::path::PathBuf;

use sikkatu_model::roof::{edges, slopes_of, EdgeKind, Slope};
use sikkatu_model::{
    from_json_str, Deg, GrdId, GridAxis, GridDir, Level, Load, LoadWhat, Loads, LvlId, Mm, Project,
    Real, RofId, Roof, RoofEdge, RoofKind, RoofPlane, RoomKind, Space, SpcId, WalId, Wall, WtpId,
    Xy, Xyz,
};
use sikkatu_norms::weights::weights;
use sikkatu_struct::{build_loads, derive, place_of, way_down};

/// One storey 3 m high and one room between the outer lines of `xs` and `ys` on the ground of
/// `house-a`, columns where the lines cross; its frame is made under the roof `r`.
fn house(xs: &[i64], ys: &[i64], r: Roof) -> Project {
    let (x1, y1) = (xs[xs.len() - 1], ys[ys.len() - 1]);
    house_of(&[(0, 0), (x1, 0), (x1, y1), (0, y1)], xs, ys, r)
}

/// The same with the outline `ring`.
fn house_of(ring: &[(i64, i64)], xs: &[i64], ys: &[i64], r: Roof) -> Project {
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
        height_mm: Mm(3000),
        origin: None,
    }];
    p.grid.clear();
    let to = |v: &[i64]| v[v.len() - 1];
    for (dir, at, to) in [(GridDir::X, xs, to(ys)), (GridDir::Y, ys, to(xs))] {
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
    p.arch.spaces.push(Space {
        id: SpcId::new(1),
        level: LvlId::new(1),
        kind: RoomKind::Living,
        name: "room".into(),
        contour: ring.iter().map(|q| Xy::new(q.0, q.1)).collect(),
        net_area_m2: Real(1.0),
        open_sides: Default::default(),
        open_sky: None,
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
            height_mm: Mm(3000),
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

/// A roof of 45 degrees over `x0, y0, x1, y1`, `o` beyond it; its underside is at the tops of
/// the walls over their axes.
fn roof(kind: RoofKind, [x0, y0, x1, y1]: [i64; 4], o: i64) -> Roof {
    let z = |x: i64, y: i64| {
        let ends = if kind == RoofKind::Hip {
            (x - x0).min(x1 - x)
        } else {
            i64::MAX
        };
        Xyz::new(x, y, 3000 + (y - y0).min(y1 - y).min(ends))
    };
    let (a, b, c, d) = (x0 - o, y0 - o, x1 + o, y1 + o);
    let (mid, half) = ((y0 + y1) / 2, (y1 - y0) / 2);
    let rings: Vec<Vec<(i64, i64)>> = match kind {
        RoofKind::Hip => {
            let (e, f) = ((x0 + half, mid), (x1 - half, mid));
            let mut v = vec![
                vec![(a, b), (c, b), f, e],
                vec![(c, b), (c, d), f],
                vec![(c, d), (a, d), e, f],
                vec![(a, d), (a, b), e],
            ];
            v.iter_mut().for_each(Vec::dedup);
            v
        }
        _ => vec![
            vec![(a, b), (c, b), (c, mid), (a, mid)],
            vec![(c, d), (a, d), (a, mid), (c, mid)],
        ],
    };
    let plane = |ring: Vec<(i64, i64)>| RoofPlane {
        points: ring.into_iter().map(|(x, y)| z(x, y)).collect(),
    };
    Roof {
        id: RofId::new(1),
        kind,
        slope_deg: Deg(45.0),
        edge: None,
        overhang_mm: Mm(o),
        thickness_mm: None,
        planes: rings.into_iter().map(plane).collect(),
        drains: Vec::new(),
        origin: None,
    }
}

/// The same with one to two along the eaves, up to `band` inside the axes, and 45 degrees
/// from there on: every slope is two planes.
fn broken(kind: RoofKind, [x0, y0, x1, y1]: [i64; 4], o: i64, band: i64) -> Roof {
    let mut r = roof(kind, [x0, y0, x1, y1], o);
    r.edge = Some(RoofEdge {
        slope_deg: Deg(26.565_051_177_077_99),
        depth_mm: Mm(band),
    });
    let depth = |x: i64, y: i64| {
        let ends = if kind == RoofKind::Hip {
            (x - x0).min(x1 - x)
        } else {
            i64::MAX
        };
        (y - y0).min(y1 - y).min(ends)
    };
    let up = |(x, y): (i64, i64)| {
        let d = depth(x, y);
        let z = if d <= band {
            d / 2
        } else {
            band / 2 + d - band
        };
        Xyz::new(x, y, 3000 + z)
    };
    // The way in from a corner to the line between the slopes: at 45 degrees where the ends
    // have slopes too.
    let whole = r.planes.clone();
    r.planes = Vec::new();
    for q in whole {
        let ring: Vec<(i64, i64)> = q.points.iter().map(|v| (v.0 .0, v.1 .0)).collect();
        let (a, b) = (ring[0], ring[1]);
        let step = o + band;
        let (dx, dy) = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
        let aside = if kind == RoofKind::Hip { step } else { 0 };
        // Inwards is on the left of the eaves.
        let c = (a.0 + dx * aside - dy * step, a.1 + dy * aside + dx * step);
        let d = (b.0 - dx * aside - dy * step, b.1 - dy * aside + dx * step);
        for ring in [vec![a, b, d, c], [&[c, d], &ring[2..]].concat()] {
            let points = ring.into_iter().map(up).collect();
            r.planes.push(RoofPlane { points });
        }
    }
    r
}

/// The weight of a square metre of the plan of a roof of 45 degrees, kN.
fn q(kind: RoofKind) -> f64 {
    weights().roof(kind).kpa() * 2f64.sqrt()
}

/// The loads of the roof: the point each acts at and its kilonewtons.
fn of_roof(l: &Loads) -> Vec<((f64, f64), f64, bool)> {
    let roof = l.cases[2]
        .loads
        .iter()
        .filter(|x| x.what() == LoadWhat::Roof);
    let f = |v: Mm| v.0 as f64;
    roof.map(|x| match x {
        Load::Line { a, b, kn_m, .. } => {
            assert_eq!(kn_m[0], kn_m[1]);
            let mid = ((f(a.0) + f(b.0)) / 2.0, (f(a.1) + f(b.1)) / 2.0);
            (mid, x.kn(), true)
        }
        Load::Point { at, .. } => ((f(at.0), f(at.1)), x.kn(), false),
        _ => panic!("{x:?}"),
    })
    .collect()
}

/// The sums of the lines on the beam at `y`, of the points at each place.
fn lines_at(all: &[((f64, f64), f64, bool)], on: impl Fn(f64, f64) -> bool, line: bool) -> f64 {
    let here = all.iter().filter(|(q, _, l)| on(q.0, q.1) && *l == line);
    here.map(|x| x.1).sum()
}

fn near(got: f64, want: f64, off: f64, what: &str) {
    assert!((got - want).abs() <= off, "{what}: {got} for {want}");
}

/// Four slopes that meet in a point: the opposite hips lean on each other and stand on the
/// corners.
#[test]
fn a_pyramid_stands_on_its_walls_and_corners() {
    let p = house(
        &[0, 6000],
        &[0, 6000],
        roof(RoofKind::Hip, [0, 0, 6000, 6000], 0),
    );
    let all = of_roof(&build_loads(&p, 1).unwrap().0);
    let q = q(RoofKind::Hip);
    near(all.iter().map(|x| x.1).sum(), 36.0 * q, 0.05, "the roof");
    for (x, y) in [
        (0.0, 3000.0),
        (6000.0, 3000.0),
        (3000.0, 0.0),
        (3000.0, 6000.0),
    ] {
        let wall = |a: f64, b: f64| if y == 3000.0 { a == x } else { b == y };
        near(lines_at(&all, wall, true), 4.5 * q, 0.02, "a wall");
    }
    for (x, y) in [(0.0, 0.0), (6000.0, 0.0), (6000.0, 6000.0), (0.0, 6000.0)] {
        let corner = |a: f64, b: f64| (a, b) == (x, y);
        near(lines_at(&all, corner, false), 4.5 * q, 0.02, "a corner");
    }
}

/// A hip with a ridge of 2 m over 8 by 6 m: a hip takes `4.5 q` with its middle two thirds of
/// the way up, so a third of it to the corner and two to the end of the ridge, where the
/// rafters across it take them to the long walls, half to each.
#[test]
fn a_hip_leans_on_the_rafters_at_the_end_of_the_ridge() {
    let p = house(
        &[0, 4000, 8000],
        &[0, 6000],
        roof(RoofKind::Hip, [0, 0, 8000, 6000], 0),
    );
    let all = of_roof(&build_loads(&p, 1).unwrap().0);
    let q = q(RoofKind::Hip);
    near(all.iter().map(|x| x.1).sum(), 48.0 * q, 0.05, "the roof");
    // The strips of rafters are half a metre wide: the middle of a hip load is a hair lower.
    let off = 0.03 * q;
    for y in [0.0, 6000.0] {
        near(
            lines_at(&all, |_, b| b == y, true),
            10.5 * q,
            off,
            "a long wall",
        );
        for x in [3000.0, 5000.0] {
            let end = |a: f64, b: f64| (a - x).abs() <= 1.0 && b == y;
            near(
                lines_at(&all, end, false),
                3.0 * q,
                off,
                "an end of the ridge",
            );
        }
        for x in [0.0, 8000.0] {
            let corner = |a: f64, b: f64| (a, b) == (x, y);
            near(lines_at(&all, corner, false), 1.5 * q, off, "a corner");
        }
    }
    for x in [0.0, 8000.0] {
        near(
            lines_at(&all, |a, _| a == x, true),
            4.5 * q,
            off,
            "a short wall",
        );
    }
}

/// A hip crosses both beams that meet at a column, a hand's breadth beside its axis: over the
/// head of the column, so its load goes straight into that. On a beam it would lie right at
/// the face of the column, where the shear of the beam is read.
#[test]
fn a_hip_over_the_head_of_a_column_rests_on_it() {
    let r = roof(RoofKind::Hip, [0, 0, 10_000, 10_000], 0);
    let mut p = house(&[0, 4000, 10_000], &[0, 4080, 10_000], r);
    // Walls across the house for the beams over them.
    for (n, a, b) in [
        (5, (4000, 0), (4000, 10_000)),
        (6, (0, 4080), (10_000, 4080)),
    ] {
        p.arch.walls.push(Wall {
            id: WalId::new(n),
            a: Xy::new(a.0, a.1),
            b: Xy::new(b.0, b.1),
            external: false,
            ..p.arch.walls[0].clone()
        });
    }
    let p = derive(&p, place_of(&p).country, 1).unwrap().0;
    let all = of_roof(&build_loads(&p, 1).unwrap().0);
    let off = |a: f64, b: f64| (a - 4000.0).abs().max((b - 4080.0).abs());
    let head = lines_at(&all, |a, b| off(a, b) == 0.0, false);
    let beside = lines_at(&all, |a, b| off(a, b) > 0.0 && off(a, b) <= 100.0, false);
    assert!(head > 1.0 && beside == 0.0, "{head} {beside}");
    let q = q(RoofKind::Hip);
    near(all.iter().map(|x| x.1).sum(), 100.0 * q, 0.05, "the roof");
}

/// A pyramid that is gentler along its eaves: each hip bends and is one rafter all the same.
/// The band, 1 m wide seen from above, is `sqrt(5) / 2` of its plan in area, the rest
/// `sqrt(2)`; a slope brings its weight half to the wall and half to its hips at every place
/// along it, as one that does not bend.
#[test]
fn a_hip_that_bends_is_one_rafter() {
    let r = broken(RoofKind::Hip, [0, 0, 6000, 6000], 0, 1000);
    assert_eq!(
        edges(&slopes_of(&r))
            .iter()
            .filter(|e| e.kind == EdgeKind::Hip)
            .count(),
        8
    );
    let p = house(&[0, 6000], &[0, 6000], r);
    let all = of_roof(&build_loads(&p, 1).unwrap().0);
    let kpa = weights().roof(RoofKind::Hip).kpa();
    let (band, rest) = (20.0 * 5f64.sqrt() / 2.0 * kpa, 16.0 * 2f64.sqrt() * kpa);
    near(all.iter().map(|x| x.1).sum(), band + rest, 0.05, "the roof");
    // A rafter from the wall to the hip, `s` long, rests with half of an even load on each
    // end. Of the band the part nearer to the wall weighs less than what is above it: over
    // s > 1 the wall takes w (s - 1/2) / s of the band and v (s - 1)^2 / 2 s of the rest.
    let (w, v) = (5f64.sqrt() / 2.0 * kpa, 2f64.sqrt() * kpa);
    let ln3 = 1.098_612_288_668_109_8;
    // The integral over s from 0 to 1 and from 1 to 3 at both halves of the wall.
    let short = w * 0.5 * 0.5;
    let long = w * (2.0 - 0.5 * ln3) + v * 0.5 * (4.0 - 2.0 * 2.0 + ln3);
    let wall = 2.0 * (short + long);
    let of_wall = lines_at(&all, |_, b| b == 0.0, true);
    near(of_wall, wall, 0.01 * wall, "a wall");
    let corner = lines_at(&all, |a, b| (a, b) == (0.0, 0.0), false);
    near(corner, (band + rest) / 4.0 - wall, 0.01 * wall, "a corner");
}

/// Whatever the lines of the frame, a roof comes down whole and in its place: the middle of
/// what the beams get is the middle of the roof, and the piles bear all of it.
#[test]
fn a_roof_comes_down_whole_and_in_its_place() {
    for kind in [RoofKind::Gable, RoofKind::Hip] {
        for (xs, ys) in [
            (vec![0, 3000, 7000, 12000], vec![0, 4000, 9000]),
            (vec![0, 5000, 10000], vec![0, 4500, 8000]),
            (vec![0, 4000, 8000, 12000], vec![0, 3500, 8500, 12000]),
        ] {
            let (w, d) = (xs[xs.len() - 1], ys[ys.len() - 1]);
            for (o, band) in [(0, None), (600, None), (900, None), (600, Some(1200))] {
                let r = match band {
                    Some(b) => broken(kind, [0, 0, w, d], o, b),
                    None => roof(kind, [0, 0, w, d], o),
                };
                let slopes = slopes_of(&r);
                let hips = edges(&slopes)
                    .iter()
                    .filter(|e| e.a[2] != e.b[2] && e.with.is_some())
                    .count();
                let parts = if band.is_some() { 2 } else { 1 };
                assert_eq!(hips, if kind == RoofKind::Hip { 4 * parts } else { 0 });
                let area: f64 = slopes.iter().map(Slope::area_mm2).sum();
                let p = house(&xs, &ys, r);
                let (l, _) = build_loads(&p, 1).unwrap();
                let all = of_roof(&l);
                let sum: f64 = all.iter().map(|x| x.1).sum();
                let want = area * 1e-6 * weights().roof(kind).kpa();
                let name = format!("{kind:?} {w} x {d}, {o} out, a band of {band:?}");
                near(sum, want, want * 0.001, &name);
                assert!(all.iter().all(|x| x.1 > 0.0), "{name}: {all:?}");
                let mid = |k: fn(&(f64, f64)) -> f64| {
                    all.iter().map(|x| k(&x.0) * x.1).sum::<f64>() / sum
                };
                near(
                    mid(|q| q.0),
                    w as f64 / 2.0,
                    60.0,
                    &format!("{name}: along x"),
                );
                near(
                    mid(|q| q.1),
                    d as f64 / 2.0,
                    60.0,
                    &format!("{name}: along y"),
                );
                let way = way_down(&p, &l);
                let piles = p.structure.piles.iter().map(|q| way.kn(q.id.as_str()));
                let house: f64 = l.cases.iter().flat_map(|c| &c.loads).map(Load::kn).sum();
                near(piles.sum(), house, house * 0.001, &name);
            }
        }
    }
}

/// An L of two wings 5 m wide under one hip roof (`tests/roof/rf03.json`): the rafters of the
/// inner slopes stand on the one along the valley, which leans on the hip of the outer corner.
#[test]
fn a_valley_takes_the_rafters_above_it() {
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
    let mut over = roof(RoofKind::Hip, [0, 0, 1000, 1000], 0);
    let up = |q: (i64, i64)| Xyz::new(q.0, q.1, if [c, e, n].contains(&q) { 5500 } else { 3000 });
    let plane = |ring: Vec<(i64, i64)>| RoofPlane {
        points: ring.into_iter().map(up).collect(),
    };
    over.planes = rings.into_iter().map(plane).collect();
    let lines = [0, 5000, 10_000];
    let p = house_of(&r, &lines, &lines, over);
    let all = of_roof(&build_loads(&p, 1).unwrap().0);
    let q = q(RoofKind::Hip);
    near(all.iter().map(|x| x.1).sum(), 75.0 * q, 0.08, "the roof");
    assert!(all.iter().all(|x| x.1 > 0.0), "{all:?}");
    // Where the outer slopes lean on the inner ones, over 2.5 to 5 m from the corner, half of
    // each pair of rafters stands on the valley: 9.375 q, 3.889 m from the corner; the hip
    // below it takes 3.125 q at 1.667 m. By the lever over the 5 m between the outer corner
    // and the inner one:
    let at = |x: f64, y: f64| lines_at(&all, |a, b| (a, b) == (x, y), false);
    let off = 0.05 * q;
    near(at(5000.0, 5000.0), 25.0 / 3.0 * q, off, "the inner corner");
    near(at(0.0, 0.0), 25.0 / 6.0 * q, off, "the outer corner");
    near(
        lines_at(&all, |_, b| b == 0.0, true),
        14.0625 * q,
        off,
        "a wall 10 m long",
    );
    // By symmetry about the diagonal the two wings get the same.
    assert!((at(10_000.0, 0.0) - at(0.0, 10_000.0)).abs() < 1e-6);
    let sum = all.iter().map(|x| x.1).sum::<f64>();
    let mid = all.iter().map(|x| x.0 .0 * x.1).sum::<f64>() / sum;
    // The middle of the plan: 50 m² about 5000 and 25 about 2500.
    near(mid, (50.0 * 5000.0 + 25.0 * 2500.0) / 75.0, 60.0, "along x");
}

/// Inside, a column goes on up to the roof of a gable, where a beam joins its head to that of a
/// neighbour; under a hip it ends with its storey, wherever it stands: the posts of the roof go up
/// from there. A beam under the roof never comes through it.
#[test]
fn columns_rise_to_the_roof_where_a_beam_joins_them() {
    let tops = |xs: &[i64], ys: &[i64], kind| {
        let ends = [0, 0, xs[xs.len() - 1], ys[ys.len() - 1]];
        let p = house(xs, ys, roof(kind, ends, 600));
        let slopes = slopes_of(&p.arch.roofs[0]);
        for b in &p.structure.beams {
            let node = |n: &sikkatu_model::GrdId| {
                p.grid.iter().find(|g| &g.id == n).unwrap().pos_mm.0 as f64
            };
            for n in [&b.a, &b.b] {
                let (x, y) = (node(&n.x), node(&n.y));
                let under = slopes
                    .iter()
                    .map(|s| s.z(x, y))
                    .fold(f64::INFINITY, f64::min);
                assert!(top(b) as f64 <= under + 1.0, "{} at {x}, {y}", b.id);
            }
        }
        let inside = p.structure.columns.iter().filter(|c| {
            let (x, y) = (node_at(&p, &c.node.x), node_at(&p, &c.node.y));
            0 < x && x < ends[2] && 0 < y && y < ends[3]
        });
        let raised = p.structure.beams.iter().filter(|b| top(b) > 3000).count();
        (inside.map(|c| c.top_z_mm.0).collect::<Vec<_>>(), raised)
    };
    // 4 m from both ends, or 3 and 5 m.
    for xs in [[0, 4000, 8000, 12000], [0, 3000, 7000, 12000]] {
        assert_eq!(
            tops(&xs, &[0, 5000, 10000], RoofKind::Hip),
            (vec![3000, 3000], 0)
        );
    }
    // The columns in the gables reach the roof too. Those inside stand free for almost 5 m over the
    // storey: twice that in sides of a twentieth of it is 500 mm, and half of these are 250 mm lower
    // than the ridge.
    assert_eq!(
        tops(&[0, 3000, 7000, 12000], &[0, 5000, 10000], RoofKind::Gable),
        (vec![7750, 7750], 3)
    );
}

/// One that stands free so high that it has to be wider than others goes on up under the ridge of
/// a steep gable: with all of its head it stays under the slopes, though it has grown for that.
#[test]
fn a_wide_column_ends_under_the_slopes() {
    let (w, d) = (11_800, 15_000);
    let r = roof(RoofKind::Gable, [0, 0, w, d], 300);
    let p = house(&[0, 3900, 7400, w], &[0, 3600, 7300, 10_700, d], r);
    let side = |c: &sikkatu_model::Column| {
        let s = p.lib.sections.iter().find(|s| s.id == c.section);
        s.unwrap().h_mm.0
    };
    let wide = p.structure.columns.iter().filter(|c| side(c) > 400);
    assert!(wide.count() >= 4);
    for c in p.structure.columns.iter().filter(|c| c.top_z_mm.0 > 3000) {
        let y = node_at(&p, &c.node.y);
        for y in [y - side(c) / 2, y + side(c) / 2] {
            assert!(c.top_z_mm.0 <= 3000 + y.min(d - y), "{} at {y}", c.id);
        }
    }
}

/// A gable that turns with the wings of a house has a valley: a post of its frame has to stand
/// there, on a beam at the top of the storey. The columns end with that, those under its ridges
/// too, and no beam lies higher.
#[test]
fn columns_end_with_their_storey_under_a_valley() {
    let r = [
        (0, 0),
        (14_000, 0),
        (14_000, 8000),
        (8000, 8000),
        (8000, 14_000),
        (0, 14_000),
    ];
    let (c, e, n) = ((4000, 4000), (14_000, 4000), (4000, 14_000));
    let rings = [
        vec![r[0], r[1], e, c],
        vec![r[2], r[3], c, e],
        vec![r[3], r[4], n, c],
        vec![r[5], r[0], c, n],
    ];
    let mut over = roof(RoofKind::Gable, [0, 0, 1000, 1000], 0);
    let up = |q: (i64, i64)| Xyz::new(q.0, q.1, if [c, e, n].contains(&q) { 7000 } else { 3000 });
    let plane = |ring: Vec<(i64, i64)>| RoofPlane {
        points: ring.into_iter().map(up).collect(),
    };
    over.planes = rings.into_iter().map(plane).collect();
    let lines = [0, 4000, 8000, 14_000];
    let p = house_of(&r, &lines, &lines, over);
    let tops: Vec<i64> = p.structure.columns.iter().map(|c| c.top_z_mm.0).collect();
    assert!(
        tops.len() >= 10 && tops.iter().all(|z| *z == 3000),
        "{tops:?}"
    );
    let node = |c: &sikkatu_model::Column| (node_at(&p, &c.node.x), node_at(&p, &c.node.y));
    assert!(p.structure.columns.iter().any(|q| node(q) == c));
    assert!(p.structure.beams.iter().all(|b| top(b) <= 3000));
}

/// The top of a beam: that of its storey unless it says another.
fn top(b: &sikkatu_model::Beam) -> i64 {
    b.top_z_mm.map_or(3000, |z| z.0)
}

fn node_at(p: &Project, id: &GrdId) -> i64 {
    p.grid.iter().find(|g| &g.id == id).unwrap().pos_mm.0
}
