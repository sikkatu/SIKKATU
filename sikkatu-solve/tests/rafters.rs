// SPDX-License-Identifier: AGPL-3.0-or-later
//! The timber or steel frame of a roof (PR 5.7) against sums by hand, and what holds for every
//! roof: it comes down whole, its members lie in their planes, none needs more than its
//! strength, and the check of `sikkatu-verify`, which reckons it another way, finds nothing.

use std::collections::BTreeMap;
use std::path::PathBuf;

use sikkatu_model::lang::{with, Lang};
use sikkatu_model::rafters::{
    bodies, Detail, Fix, Foot, FootKind, JointKind, Member, Part, PartKind, PinKind, RafterKind,
    RoofFrame, RoofGiven, Thing, What, Why,
};
use sikkatu_model::roof::{measure, slopes_of, Slope};
use sikkatu_model::solid::{add, scale, sub, unit, Solid};
use sikkatu_model::{
    from_json_str, sha256_hex, Deg, Fact, GrdId, GridAxis, GridDir, Level, LvlId, Mm, Project,
    Real, RofId, Roof, RoofEdge, RoofKind, RoofPlane, RoomKind, Snow, Source, Space, SpcId, WalId,
    Wall, WtpId, Xy, Xyz,
};
use sikkatu_norms::weights::{weights, G};
use sikkatu_solve::roof::{frame, snow_held, takes, Fell, Given, Refused};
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
        drains: Vec::new(),
        origin: None,
    }
}

/// The outline of an L: a wing `w` long and `a` wide along x, one `d` long and `b` wide along y,
/// both from the corner at the zero.
struct Ell {
    w: i64,
    d: i64,
    a: i64,
    b: i64,
    /// Seen in a mirror along x, along y.
    turned: [bool; 2],
}

impl Ell {
    /// A place as it is in the mirrors.
    fn seen(&self, (x, y): (i64, i64)) -> (i64, i64) {
        let of = |v: i64, all: i64, turned: bool| if turned { all - v } else { v };
        (of(x, self.w, self.turned[0]), of(y, self.d, self.turned[1]))
    }

    /// Counter-clockwise.
    fn ring(&self) -> Vec<(i64, i64)> {
        let (w, d, a, b) = (self.w, self.d, self.a, self.b);
        let ring = [(0, 0), (w, 0), (w, a), (b, a), (b, d), (0, d)];
        let mut ring: Vec<_> = ring.into_iter().map(|q| self.seen(q)).collect();
        if self.turned[0] != self.turned[1] {
            ring.reverse();
        }
        ring
    }

    /// Its roof, of the same slopes as [`roof`]: hips over the outer corner and the ends of the
    /// wings, or gables over those, a valley over the inner corner, and a short hip between the
    /// ridges where one wing is wider than the other.
    fn roof(&self, kind: RoofKind, o: i64, tan: f64, edge: Option<(f64, i64)>) -> Roof {
        // The wider wing first: else x and y change places.
        let swap = self.a < self.b;
        let (w, d, a, b) = if swap {
            (self.d, self.w, self.b, self.a)
        } else {
            (self.w, self.d, self.a, self.b)
        };
        let up = |t: i64| match edge {
            Some((low, to)) if t > to => low * to as f64 + tan * (t - to) as f64,
            Some((low, _)) => low * t as f64,
            None => tan * t as f64,
        };
        let at = |x: i64, y: i64, t: i64| (x, y, TOP + up(t).round() as i64);
        let gable = kind == RoofKind::Gable;
        // The corners of the outline so far in from its walls; a gable goes on beyond them.
        let (ex, ey) = (
            |t: i64| if gable { w + o } else { w - t },
            |t: i64| if gable { d + o } else { d - t },
        );
        let corners = |t: i64| {
            [
                at(t, t, t),
                at(ex(t), t, t),
                at(ex(t), a - t, t),
                at(b - t, a - t, t),
                at(b - t, ey(t), t),
                at(t, ey(t), t),
            ]
        };
        let of_end = |wall: usize| gable && (wall == 1 || wall == 4);
        let mut all: Vec<Vec<(i64, i64, i64)>> = Vec::new();
        let mut from = -o;
        if let Some((_, to)) = edge {
            let (p, q) = (corners(from), corners(to));
            for wall in (0..6).filter(|i| !of_end(*i)) {
                let next = (wall + 1) % 6;
                all.push(vec![p[wall], p[next], q[next], q[wall]]);
            }
            from = to;
        }
        let (h, g) = (a / 2, b / 2);
        let (star, top) = (at(g, a - g, g), at(h, h, h));
        let (first, second) = (at(ex(h), h, h), at(g, ey(g), g));
        let [c0, c1, c2, c3, c4, c5] = corners(from);
        let whole = [
            vec![c0, c1, first, top],
            vec![c1, c2, first],
            vec![c2, c3, star, top, first],
            vec![c3, c4, second, star],
            vec![c4, c5, second],
            vec![c5, c0, top, star, second],
        ];
        let whole = whole.into_iter().enumerate();
        all.extend(whole.filter(|(i, _)| !of_end(*i)).map(|x| x.1));
        let odd = [swap, self.turned[0], self.turned[1]];
        let odd = odd.iter().filter(|v| **v).count() % 2 == 1;
        let plane = |mut ring: Vec<(i64, i64, i64)>| {
            ring.dedup();
            if odd {
                ring.reverse();
            }
            let put = |(x, y, z): (i64, i64, i64)| {
                let (x, y) = self.seen(if swap { (y, x) } else { (x, y) });
                Xyz::new(x, y, z)
            };
            RoofPlane {
                points: ring.into_iter().map(put).collect(),
            }
        };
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
            planes: all.into_iter().map(plane).collect(),
            drains: Vec::new(),
            origin: None,
        }
    }
}

/// One storey 3 m high under the roof `r` on the ground of `house-a`, columns where the lines
/// `xs` and `ys` cross; the first and the last of them are its walls.
fn house(xs: &[i64], ys: &[i64], r: Roof) -> Project {
    let last = |v: &[i64]| v[v.len() - 1];
    let (w, d) = (last(xs), last(ys));
    house_over(&[(0, 0), (w, 0), (w, d), (0, d)], xs, ys, r)
}

/// The same with walls along `ring`.
fn house_over(ring: &[(i64, i64)], xs: &[i64], ys: &[i64], r: Roof) -> Project {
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

/// Two wings `a` wide, as long again beyond each other, with gables at their ends, columns under
/// their ridges and so much snow.
fn alike(a: i64, o: i64, tan: f64, edge: Option<(f64, i64)>, snow: f64) -> Project {
    let ell = Ell {
        w: 2 * a,
        d: 2 * a,
        a,
        b: a,
        turned: [false; 2],
    };
    let at = [0, a / 2, a, 3 * a / 2, 2 * a];
    let r = ell.roof(RoofKind::Gable, o, tan, edge);
    let mut p = house_over(&ell.ring(), &at, &at, r);
    snowed_in(&mut p, snow);
    p
}

const COVERING: f64 = 0.6;

/// Battens of 50 x 50 mm every 340 mm under tiles, kPa.
const BATTENS: f64 = 0.05 * 0.05 * 500.0 * G / 1000.0 / 0.34;

/// Snow that lies as high everywhere on a slope.
fn even(kpa: f64) -> Fell {
    Fell { kpa, more: 0.0 }
}

/// What the roof of `p` is chosen for: under `snow` kPa on the ground, lying as it does on the
/// frame of the house.
fn given(p: &Project, material: RafterKind, snow: f64) -> Given {
    let norms = sikkatu_norms::package("sp-ru").unwrap();
    let ways = snow_ways(p, norms, snow).ways;
    let slopes = slopes_of(&p.arch.roofs[0]);
    // On a slope of several parts it gathers in a valley.
    let on_plane = |(on, s): (&Vec<sikkatu_struct::Patch>, &Slope)| {
        let most = on.iter().map(|q| q.kpa).fold(0.0, f64::max);
        match on.len() {
            0 | 1 => even(most),
            _ => Fell {
                kpa: norms.snow_on_roof(snow, 0.0),
                more: norms.snow_valley().at_line(s.degrees()),
            },
        }
    };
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
            .map(|w| w.on[0].iter().zip(&slopes).map(on_plane).collect())
            .collect(),
        repair_kpa: 0.7,
        snow_gamma: 1.4,
        repair_gamma: 1.3,
        norms: sha256_hex(b"norms"),
    }
}

/// The same as `roof.run` has it: the covering by its layers, and the snow of the frame of the
/// house, which is that of a slope with guards.
fn as_run(p: &Project, material: RafterKind, snow: f64) -> Given {
    let norms = sikkatu_norms::package("sp-ru").unwrap();
    let mut g = given(p, material, snow);
    let roof = &p.arch.roofs[0];
    let laid = weights().roof(roof.kind).layers.iter();
    let kg: f64 = laid.filter(|l| l.key != "rafters").map(|l| l.kg_m2).sum();
    g.covering_kpa = kg * G / 1000.0;
    for (fell, s) in g.snow[0].iter().zip(slopes_of(roof)) {
        let held = norms.snow_on_roof(snow, snow_held(s.degrees()));
        assert!(fell.kpa >= held, "{fell:?} for {held}");
    }
    // Where no snow falls it is hot, and the wind is the stronger.
    if snow == 0.0 {
        (g.place.wind_kpa, g.place.hot) = (0.6, true);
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

/// The covering, its battens and the members come down to the concrete, no more and no less, but
/// for the straps across the slopes, a hundredth of all; with the snow as it falls, or the men, at
/// least that.
fn comes_down_whole(p: &Project, f: &RoofFrame, covering: f64, what: &str) {
    let m = measure(&slopes_of(&p.arch.roofs[0]));
    // The boards are bought with what their ends are cut off.
    let left = |x: &Part| {
        let one = f.members.iter().find(|m| m.mark == x.mark);
        let way = one.map(|m| [0, 1, 2].map(|k| (m.b[k] - m.a[k]) as f64));
        let long = way.map(|v| v.iter().map(|v| v * v).sum::<f64>().sqrt());
        long.map_or(1.0, |v| (v / x.length_mm as f64).min(1.0))
    };
    let borne = |x: &&Part| !matches!(x.kind, PartKind::Plate | PartKind::Brace);
    let borne = f.parts.iter().filter(borne);
    let own: f64 = borne.map(|x| x.kg * left(x)).sum();
    let want = m.area_mm2 / 1e6 * covering + own * G / 1000.0;
    let got: f64 = f.feet.iter().map(|x| x.weight_kn).sum();
    // Every piece of every slope lies on something.
    near(got, want, 0.015, &format!("{what}: the weight"));
    let least = f
        .loads
        .snow_kpa
        .min(f.loads.snow_edge_kpa.unwrap_or(f64::MAX));
    let more = least.max(f.loads.repair_kpa) * m.plan_mm2 / 1e6;
    let most: f64 = f.feet.iter().map(|x| x.most_kn).sum();
    assert!(
        most >= 0.97 * (want + more),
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
    let snow = g.snow.iter().flatten().map(Fell::most).fold(0.0, f64::max);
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

/// Two wings alike, 5 m wide, gables at their ends: the leg of the valley goes from the inner
/// corner of the walls to the post where the ridges meet, 2.5 m off along both, and 300 mm beyond
/// the walls. The short rafters of both its slopes leave half of their load on it: it bears a
/// triangle, the most at the eaves and nothing at the post.
#[test]
fn a_leg_of_a_valley_bears_a_triangle() {
    let p = alike(5000, 300, 0.5, None, 0.0);
    let f = framed(&p, RafterKind::Timber, 0.0);
    let [leg] = of(&f, PartKind::Valley)[..] else {
        panic!("one leg")
    };
    // By the metre of its plan, with men on the roof: the covering and the rafters by the slope,
    // and the leg itself, two boards of 50 x 200 mm.
    let made = (leg.made.n, leg.made.b_mm, leg.made.h_mm);
    assert_eq!((made, f.spacing_mm), ((2, 50.0, 200.0), 600));
    let weigh = |b: f64, h: f64| 1.1 * b * h * 1e-6 * 500.0 * G / 1000.0;
    let jack = of(&f, PartKind::Jack)[0].made.h_mm;
    let dead = 1.2 * (COVERING + BATTENS) + weigh(50.0, jack) / 0.6;
    let q = dead * 1.25f64.sqrt() + 1.3 * f.loads.repair_kpa;
    let own = weigh(100.0, 200.0) * 1.125f64.sqrt();
    // Metres along it in plan from the corner of the walls.
    let root = std::f64::consts::SQRT_2;
    let (long, beyond) = (2.5 * root, 0.3 * root);
    let bears = |s: f64| q * (2.5 - s / root) / root + own;
    let step = (long + beyond) / 2000.0;
    let places = || (0..2000).map(|i| (f64::from(i) + 0.5) * step - beyond);
    let post = places().map(|s| bears(s) * s * step).sum::<f64>() / long;
    let bends = |at: f64| {
        let over = places().filter(|s| *s > at);
        post * (long - at) - over.map(|s| bears(s) * (s - at) * step).sum::<f64>()
    };
    let most = (0..100).map(|k| bends(long * f64::from(k) / 100.0));
    // Beside its upper end there is no room for a short rafter: what lies there comes down on the
    // leg alone, where the sum gives half of it to the ridge.
    let more = leg.m_knm / most.fold(0.0, f64::max);
    assert!((1.0..1.08).contains(&more), "its moment: {more}");
    comes_down_whole(&p, &f, COVERING, "a valley");
}

/// The same house, without snow or men. The hip over the outer corner and the leg of the valley lie
/// in one line and lean on each other where they meet: each pushes at its corner as much as the
/// other does. The ridge goes on from there over a post 2.5 m farther to the one in the gable, 5 m
/// beyond that: the middle one bears what the theorem of three moments gives it, and a little more
/// for what the legs leave on the end of the ridge.
#[test]
fn legs_lean_on_each_other_and_posts_bear_the_ridges() {
    let p = alike(5000, 300, 0.5, None, 0.0);
    let f = framed(&p, RafterKind::Timber, 0.0);
    let push = |of: Option<PartKind>| {
        let mut feet = f.joints.iter().filter(|j| j.kind == JointKind::HipFoot);
        feet.find(|j| j.of == of).unwrap().shear_kn
    };
    near(
        push(Some(PartKind::Valley)),
        push(None),
        0.1,
        "their thrust",
    );

    let weigh = |b: f64, h: f64| b * h * 1e-6 * 500.0 * G / 1000.0;
    let high = of(&f, PartKind::Rafter)[0].made.h_mm;
    let q = (COVERING + BATTENS + weigh(50.0, high) / 0.6) * 1.25f64.sqrt();
    let ridge = &of(&f, PartKind::Ridge)[0].made;
    let own = weigh(ridge.b_mm, ridge.h_mm);
    // From a slope that goes down to a wall 2.5 m off and 300 mm beyond it, and from one that ends
    // in the valley, as far as the ridge is from that.
    let whole = q * (2.5 / 2.0 - 0.3 * 0.3 / 5.0);
    let line = |x: f64| own + whole + if x < 2.5 { q * x / 2.0 } else { whole };
    let sum = |of: &dyn Fn(f64) -> f64| {
        let step = 2.5 / 1000.0;
        let places = (0..1000).map(|i| (f64::from(i) + 0.5) * step);
        places.map(|x| of(x) * step).sum::<f64>()
    };
    let (a, b, w) = (2.5, 5.0, line(3.0));
    let end = w * 0.3 * 0.3 / 2.0;
    let near_side = sum(&|x| line(x) * x * (a * a - x * x)) / a;
    let middle = (near_side + w * b * b * b / 4.0 - b * end) / (2.0 * (a + b));
    let bears = sum(&|x| line(x) * x / a) + middle / a + w * b / 2.0 + (middle - end) / b;
    let post = f.feet.iter().find(|x| x.at[..2] == [5000, 2500]).unwrap();
    let more = post.weight_kn / bears;
    assert!(
        (1.0..1.15).contains(&more),
        "{} for {bears}",
        post.weight_kn
    );
}

/// A short rafter under much snow lies on the shelf of a steel hanger at the side of its hip, or
/// of its valley. The screws of the plate behind that take what comes down, and the uppermost of
/// them what turns the hanger away from the wood.
#[test]
fn a_hanger_holds_a_short_rafter() {
    let p = alike(8000, 600, 0.4, None, 2.1);
    let mut g = as_run(&p, RafterKind::Timber, 2.1);
    g.place.wind_kpa = 0.0;
    let f = frame(&p, &p.arch.roofs[0], &g).unwrap();
    assert_eq!(another_way(&p, &f), Vec::<String>::new());
    let own = f.joints.iter().filter(|j| j.kind == JointKind::Jack);
    let own: Vec<_> = own.collect();
    assert_eq!(own.len(), 2, "at the hips and at the valley");
    for j in own {
        let [Fix::Hanger {
            n,
            rows,
            d_mm,
            l_mm,
            low_mm,
            apart_mm: [_, up],
            shelf_mm,
            ..
        }] = j.held[..]
        else {
            panic!("{:?}", j.held)
        };
        assert_eq!((d_mm, l_mm, shelf_mm), (5.0, 60.0, 60.0));
        // Each screw behind a steel plate: 3.1 d^2 of kilonewtons and centimetres, less by the
        // root of two thirds under snow; pulled out, 1.5 MPa of its surface in the wood, all but
        // its tip, two thirds of that (SP 64, 8.13 and 8.24).
        let one = 3.1 * 0.25 * 0.66f64.sqrt();
        let holds = std::f64::consts::PI * 5.0 * (60.0 - 4.0 - 5.0) * 1.5 * 0.66 / 1000.0;
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let along = j.press_kn.max(j.pull_kn) * half;
        let sheared = (j.shear_kn * j.shear_kn + along * along).sqrt() / f64::from(n);
        // The rafter lies on the outer two thirds of the shelf, at half of a right angle to the
        // leg; the plate turns about its lower edge, 8 mm under the shelf.
        let turns = j.shear_kn * (4.0 + 40.0 * half);
        let far = |i: u32| low_mm + 8.0 + f64::from(i) * up;
        let all: f64 = (0..rows).map(|i| far(i) * far(i)).sum::<f64>() * f64::from(n / rows);
        let pulled = turns * far(rows - 1) / all + j.pull_kn * half / f64::from(n);
        let (u, v) = (sheared / one, pulled / holds);
        near(j.used, (u * u + v * v).sqrt(), 0.04, "its screws");
    }
}

/// Short rafters end on the boards over the bend of a hip or a valley: the bolts of those stand
/// where no rafter lies on their heads.
#[test]
fn short_rafters_end_beside_the_bolts_of_a_leg() {
    let p = alike(7000, 500, 0.5, Some((0.3, 1100)), 1.0);
    let f = framed(&p, RafterKind::Timber, 1.0);
    let part = |m: &Member| f.parts.iter().find(|x| x.mark == m.mark).unwrap();
    let on_leg = |d: &&Detail| {
        let leg = matches!(d.of, Some(PartKind::Hip | PartKind::Valley));
        leg && matches!(d.kind, JointKind::Break | JointKind::Splice)
    };
    let mut bolts = 0;
    for d in f.details.iter().filter(on_leg) {
        let own = d.members.iter().map(|i| &f.members[*i]);
        let jacks = own.filter(|m| part(m).kind == PartKind::Jack);
        let jacks = jacks.flat_map(|m| bodies(m, &part(m).made));
        let jacks: Vec<Solid> = jacks.map(|s| s.moved(|q| d.local(q))).collect();
        assert!(!jacks.is_empty(), "{:?} of {:?}", d.kind, d.of);
        for pin in d.pins.iter().filter(|x| x.what == PinKind::Bolt) {
            bolts += 1;
            let way = unit(sub(pin.b, pin.a));
            let heads = [(pin.a, -5.0), (pin.b, 5.0)].map(|(q, far)| add(q, scale(way, far)));
            let free = |q: &[f64; 3]| !jacks.iter().any(|s| s.holds(*q));
            assert!(
                heads.iter().all(free),
                "{:?} of {:?}: {pin:?}",
                d.kind,
                d.of
            );
        }
    }
    assert!(bolts >= 8, "{bolts}");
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
            let sides = || (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]));
            // Over it an odd number of its sides goes from left to right, or one is near by.
            let over = sides().filter(|(a, b)| {
                let through = (a[0] > x) != (b[0] > x);
                through && a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]) > y
            });
            let near = sides().any(|(a, b)| {
                let d = [b[0] - a[0], b[1] - a[1]];
                let long = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1.0);
                let on = ((x - a[0]) * d[0] + (y - a[1]) * d[1]) / long;
                let off = ((y - a[1]) * d[0] - (x - a[0]) * d[1]) / long;
                off.abs() <= 3.0 && on >= -3.0 && on <= long + 3.0
            });
            over.count() % 2 == 1 || near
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
        let over = m.over_mm.unwrap_or_default();
        let askew = i64::from(m.turn_deg.is_some_and(|t| t % 90 != 0));
        let more = [askew * 100, m.tip_mm.unwrap_or(0)];
        let own = seats.chain(ends.concat()).chain(over.concat());
        let own: Vec<i64> = own.chain(more).collect();
        let first = by.entry(&m.mark).or_insert_with(|| own.clone());
        let near = |(a, b): (&i64, &i64)| (a - b).abs() <= NEAR_MM;
        let same = first.len() == own.len() && first.iter().zip(&own).all(near);
        assert!(same, "{what}: {} is cut {first:?} and {own:?}", m.mark);
    }
}

/// Works out those of the roofs that are of one kind, each over a house of any size with its
/// columns anywhere, the sheets for every third. Those it finds no frame for are told.
fn any(of: RoofKind) -> Vec<String> {
    let mut d = Dice(917);
    let mut refused = Vec::new();
    for i in 0..ROOFS {
        let (w, deep) = (d.next(50, 200) * 100, d.next(45, 175) * 100);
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
        stands(&p, &f, g.covering_kpa, i / 4 % 3 == 0, &what);
        assert_eq!(f.braces.is_empty(), kind == RoofKind::Hip, "{what}");
    }
    refused
}

/// What holds for every frame: the weight comes down whole, the members lie in their slopes, none
/// needs more than its strength, a mark is cut one way, the check finds nothing, and where they
/// are asked for the sheets can be read and list all that they name.
fn stands(p: &Project, f: &RoofFrame, covering: f64, sheets: bool, what: &str) {
    comes_down_whole(p, f, covering, what);
    lies_in_the_roof(p, f, what);
    enough(f, what);
    one_cut_a_mark(f, what);
    assert_eq!(another_way(p, f), Vec::<String>::new(), "{what}");
    if sheets {
        let sheets = sikkatu_docs::rafters::papers(p, f).unwrap();
        for (name, dxf) in &sheets {
            let faults = sikkatu_docs::legible::faults(dxf);
            assert_eq!(faults, Vec::<String>::new(), "{what}: {name}");
        }
        // The bolts, angles and plates of the joints are all on the lists.
        let missed = sikkatu_docs::rafters::unlisted(&sheets);
        assert_eq!(missed, Vec::<String>::new(), "{what}");
    }
}

/// So many roofs over houses that are an L, of all sizes and seen from all sides.
const ELLS: usize = 64;

/// A house that is an L with its roof, as it is made up.
struct MadeUp {
    what: String,
    material: RafterKind,
    ell: Ell,
    roof: Roof,
    /// Its walls and columns.
    xs: Vec<i64>,
    ys: Vec<i64>,
    snow: f64,
}

impl MadeUp {
    fn house(&self) -> Project {
        let mut p = house_over(&self.ell.ring(), &self.xs, &self.ys, self.roof.clone());
        snowed_in(&mut p, self.snow);
        p
    }
}

/// The `i`-th of the houses that are an L: with hips or with gables at the ends of both wings;
/// where one wing is as wide as the other both ridges end at one place. The columns inside are
/// anywhere, or, of every second pair, near the ridges. The next of a kind are of the other
/// material.
fn made_up(d: &mut Dice, i: usize) -> MadeUp {
    let kind = [RoofKind::Hip, RoofKind::Gable][i % 2];
    let (a, b) = (d.next(24, 45) * 200, d.next(24, 45) * 200);
    let b = if i % 8 < 2 { a } else { b };
    let ell = Ell {
        w: b + d.next(20, 80) * 100,
        d: a + d.next(20, 80) * 100,
        a,
        b,
        turned: [d.next(0, 1) == 1, d.next(0, 1) == 1],
    };
    let tan = d.next(27, 75) as f64 / 100.0;
    let edge = (i % 5 == 4).then(|| (tan * 0.6, a.min(b) / 600 * 100));
    let roof = ell.roof(kind, d.next(3, 9) * 100, tan, edge);
    // Walls along both sides of each wing, columns between them.
    let mut along = |first: i64, all: i64, turned: bool| {
        let mut out = match i % 4 {
            0 | 1 => lines(d, first),
            _ => vec![0, first / 2 + d.next(-14, 14) * 50, first],
        };
        let more = lines(d, all - first);
        out.extend(more[1..].iter().map(|v| first + v));
        if turned {
            out = out.iter().rev().map(|v| all - v).collect();
        }
        out
    };
    let xs = along(ell.b, ell.w, ell.turned[0]);
    let ys = along(ell.a, ell.d, ell.turned[1]);
    let snow = [0.0, 1.0, 1.5, 2.1][(i / 2) % 4];
    let material = [RafterKind::Timber, RafterKind::Steel][(i / 8) % 2];
    let (w, d) = (ell.w, ell.d);
    MadeUp {
        what: format!("{material:?} {i}: {kind:?} {w}x{d} {a}x{b} {tan} {edge:?} {snow} kPa"),
        material,
        ell,
        roof,
        xs,
        ys,
        snow,
    }
}

/// Works out those of the first of them, so many, that are asked for, the sheets of every third
/// pair; those it finds no frame for are told.
fn any_ell(first: usize, of: impl Fn(usize, RoofKind) -> bool, sheets: bool) -> Vec<String> {
    let mut d = Dice(2_027);
    let mut refused = Vec::new();
    let all = (0..first).map(|i| (i, made_up(&mut d, i)));
    for (i, m) in all.filter(|(i, m)| of(*i, m.roof.kind)) {
        let (what, p) = (&m.what, m.house());
        let g = as_run(&p, m.material, m.snow);
        let f = match frame(&p, &p.arch.roofs[0], &g) {
            Ok(f) => f,
            Err(e) => {
                refused.push(format!("{what}: {e:?}"));
                continue;
            }
        };
        if i % 16 == 0 {
            assert_eq!(f, frame(&p, &p.arch.roofs[0], &g).unwrap(), "{what}");
        }
        stands(&p, &f, g.covering_kpa, sheets && i / 2 % 3 == 0, what);
        assert_eq!(
            f.summary.valleys.as_ref().map(|v| v.count),
            Some(1),
            "{what}"
        );
    }
    refused
}

/// But for some of timber, which a strong wind would tear off the angles that hold it, or whose hips
/// would need posts where the house has no columns: `roof.run` takes steel for those.
#[test]
fn any_gable_gets_its_frame() {
    but_for_some(&any(RoofKind::Gable), ROOFS / 4);
}

#[test]
fn any_shed_gets_its_frame() {
    but_for_some(&any(RoofKind::Shed), ROOFS / 4);
}

#[test]
fn any_hip_gets_its_frame() {
    but_for_some(&any(RoofKind::Hip), ROOFS / 2);
}

/// But for some of timber, whose valley or ridges need posts where the house has no walls, or whose
/// joints have no room for the bolts they need.
fn but_for_some(refused: &[String], first: usize) {
    let timber = refused.iter().all(|r| r.starts_with("Timber"));
    assert!(timber && refused.len() * 5 <= first, "{refused:#?}");
}

#[test]
fn any_ell_with_hips_gets_its_frame() {
    let refused = any_ell(ELLS, |_, k| k == RoofKind::Hip, true);
    but_for_some(&refused, ELLS / 2);
}

#[test]
fn any_ell_with_gables_gets_its_frame() {
    let refused = any_ell(ELLS, |_, k| k == RoofKind::Gable, true);
    but_for_some(&refused, ELLS / 2);
}

/// The sheets of a roof over two wings can be read in every language: with hangers under the short
/// rafters, with a flat bar for a hip, with slopes that bend and what is fitted there.
#[test]
fn the_sheets_over_wings_in_every_language() {
    const THEY: [usize; 3] = [7, 463, 834];
    let mut d = Dice(2_027);
    let mut told = Vec::new();
    for i in 0..=THEY[2] {
        let m = made_up(&mut d, i);
        if !THEY.contains(&i) {
            continue;
        }
        let p = m.house();
        let f = frame(&p, &p.arch.roofs[0], &as_run(&p, m.material, m.snow)).unwrap();
        for lang in Lang::ALL {
            let all = with(lang, || sikkatu_docs::rafters::papers(&p, &f)).unwrap();
            for (name, dxf) in &all {
                let faults = sikkatu_docs::legible::faults(dxf);
                let what = format!("{} {} {name}", m.what, lang.tag());
                assert_eq!(faults, Vec::<String>::new(), "{what}");
            }
        }
        told.push(f);
    }
    let held = |i: usize, is: &dyn Fn(&Fix) -> bool| {
        let f: &RoofFrame = &told[i];
        f.joints.iter().any(|j| j.held.iter().any(is))
    };
    assert!(held(0, &|f| matches!(f, Fix::Hanger { .. })));
    let flat = |x: &Part| x.kind == PartKind::Hip && x.made.name.as_deref() == Some("flat");
    assert!(told[1].parts.iter().any(flat));
    assert!(held(2, &|f| matches!(f, Fix::Covers { fitted: true, .. })));
}

/// Those of them that had something wrong with them once: steel over wings all but as wide as
/// each other, a post beside the end of a beam that bears others, a rafter lower than the ridge
/// at a gable, a post too short for its bolts, a purlin right by the ridge, a short rafter at the
/// end of a cover.
#[test]
fn ells_that_went_wrong_once() {
    const THEY: [usize; 9] = [209, 259, 262, 343, 463, 536, 720, 749, 903];
    let refused = any_ell(904, |i, _| THEY.contains(&i), true);
    assert_eq!(refused, Vec::<String>::new());
}

/// The same of a thousand, for whoever changes how a roof is worked out: half an hour in release.
#[test]
#[ignore]
fn a_thousand_ells_get_their_frames() {
    but_for_some(&any_ell(1000, |_, _| true, false), 1000);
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

/// Over a large house the wind pushes a roof with hips aside as a whole. The feet of all its
/// rafters hold it there, each as far as its angles do: the four corners take little of that, and
/// no hip has to bring it to them bent sideways.
#[test]
fn the_wind_does_not_bend_a_hip_aside() {
    let (w, d) = (17_700, 16_500);
    let r = roof(RoofKind::Hip, w, d, 900, 0.4663, None);
    let p = house(&[0, 5300, 8900, 13_100, w], &[0, 3900, 8000, 12_200, d], r);
    let f = frame(&p, &p.arch.roofs[0], &as_run(&p, RafterKind::Timber, 0.0)).unwrap();
    assert_eq!(another_way(&p, &f), Vec::<String>::new());
    let hip = &of(&f, PartKind::Hip)[0].made;
    assert!(hip.h_mm <= 300.0, "{hip:?}");
    let at_end = |v: i64, long: i64| v.min(long - v) < 400;
    let corner = |x: &Foot| at_end(x.at[0], w) && at_end(x.at[1], d);
    // Of the two ways it blows from each side one pushes, the other one lifts.
    let mut pushes = 0;
    for case in &f.brings.cases[f.brings.cases.len() - 8..] {
        let sum = |k: usize, some: &dyn Fn(&Foot) -> bool| {
            let feet = f.feet.iter().zip(case).filter(|(x, _)| some(x));
            feet.map(|(_, v)| v[k]).sum::<f64>().abs()
        };
        let along = usize::from(sum(1, &|_| true) > sum(0, &|_| true));
        let (whole, held) = (sum(along, &|_| true), sum(along, &corner));
        if whole > 20.0 {
            assert!(held < 0.2 * whole, "{held} of {whole}");
            pushes += 1;
        }
    }
    assert_eq!(pushes, 4);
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
    other.snow = vec![vec![even(1.0); 3]];
    assert_eq!(no(&r, &other), Refused::Shape);
    // Half a metre of water.
    let mut deep = g.clone();
    deep.snow = vec![vec![even(50.0); 2]];
    assert!(matches!(
        no(&r, &deep),
        Refused::Weak(_) | Refused::Joint(_)
    ));
    // Over wings hips and gables are taken, and nothing else.
    let ell = Ell {
        w: 12_000,
        d: 11_000,
        a: 6000,
        b: 5000,
        turned: [true, false],
    };
    for (kind, taken) in [
        (RoofKind::Hip, true),
        (RoofKind::Gable, true),
        (RoofKind::Shed, false),
        (RoofKind::Flat, false),
    ] {
        let mut over = ell.roof(RoofKind::Hip, 400, 0.5, None);
        if kind == RoofKind::Gable {
            over = ell.roof(kind, 400, 0.5, None);
        }
        over.kind = kind;
        let at = [0, 6000, 11_000];
        let p = house_over(&ell.ring(), &[0, 7000, 12_000], &at, over);
        assert_eq!(takes(&p, &p.arch.roofs[0]), taken, "{kind:?}");
    }
    // One that goes farther on one side than on the other.
    let mut aside = r;
    for q in &mut aside.planes[0].points {
        if q.0 .0 < 0 {
            q.0 .0 -= 500;
        }
    }
    assert_eq!(no(&aside, &g), Refused::Shape);
}

/// The wind tears at the ends of a gable and of a shed more than anywhere else, and the outer
/// rafters there bear the eaves of the gable beside them: where nails 35 mm long are too weak they
/// have nails 60 mm long, in rafters of two boards or more. Two angles of 105 mm hold 29.4 kN with
/// them, those of 90 mm 14.9 kN, of that 0.86 x 0.72 in the wind; without them there was no frame
/// for either of these roofs.
#[test]
fn the_ends_of_a_roof_hold_in_a_strong_wind() {
    let long = |kind: RoofKind, w: i64, d: i64, tan: f64| {
        let r = roof(kind, w, d, 900, tan, None);
        let p = house(&[0, w / 2, w], &[0, d / 2, d], r);
        let f = frame(&p, &p.arch.roofs[0], &as_run(&p, RafterKind::Timber, 0.0)).unwrap();
        assert_eq!(another_way(&p, &f), Vec::<String>::new());
        let edge = &of(&f, PartKind::Edge)[0].made;
        assert!(f64::from(edge.n) * edge.b_mm >= 100.0, "{edge:?}");
        let with = |j: &&sikkatu_model::rafters::Joint| {
            let own = |x: &Fix| matches!(x, Fix::Angles { l_mm, .. } if *l_mm == 60.0);
            j.held.iter().any(own)
        };
        let all: Vec<_> = f.joints.iter().filter(with).cloned().collect();
        assert!(all.iter().all(|j| j.of == Some(PartKind::Edge)));
        all
    };
    let gable = long(RoofKind::Gable, 12_000, 11_000, 0.3640);
    let foot = gable.iter().find(|j| j.kind == JointKind::Eaves).unwrap();
    // The uplift alone, and with what slides along the plate.
    let lift = foot.pull_kn / (29.4 * 0.86 * 0.72);
    let slide = foot.shear_kn / (19.7 * 0.86 * 0.72);
    assert!(
        foot.used >= lift && foot.used <= lift + slide + 0.002,
        "{foot:?}"
    );
    let shed = long(RoofKind::Shed, 10_000, 8000, 0.15);
    let middle = shed.iter().find(|j| j.kind == JointKind::Middle).unwrap();
    near(
        middle.used,
        middle.pull_kn / (14.9 * 0.86 * 0.72),
        0.005,
        "a middle",
    );
}
