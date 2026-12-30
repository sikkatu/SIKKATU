// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the norms and our practice have the bars laid, cut and bent, against a separate
//! calculation (PR 5.3): `tests/detailing/dtNN.json`.

use std::path::PathBuf;

use serde_json::Value;
use sikkatu_design::acts::{Act, Place, Run};
use sikkatu_design::bars::{listed, Alike};
use sikkatu_design::beam::{Asked, Face, Judge, Line, Row, Span, Support, Ties};
use sikkatu_design::practice::{Shop, TieBar};
use sikkatu_design::rod::{radius, P3};
use sikkatu_design::yard::{Lay, Yard};
use sikkatu_model::rebar::{BarShape, Position, Role};
use sikkatu_norms::{package, NormPackage};

fn norms() -> &'static dyn NormPackage {
    package("sp-ru").unwrap()
}

fn read(name: &str) -> Value {
    let dir = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/detailing"));
    let text = std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn number(v: &Value, at: &str) -> f64 {
    let of = v.pointer(at).and_then(Value::as_f64);
    of.unwrap_or_else(|| panic!("{at} of {v}"))
}

/// The number `at` of a set is `got` to within a millimetre.
fn within_1(v: &Value, at: &str, got: f64) {
    let want = number(v, at);
    assert!((got - want).abs() <= 1.0, "{at}: {got} for {want} of {v}");
}

/// The smooth bars of 8 mm of the sets.
fn tie() -> TieBar {
    TieBar {
        grade: "A240".into(),
        class: "A240".into(),
        d: 8.0,
        ribbed: false,
        rsw: 170.0,
    }
}

/// A beam of two spans, sheared by `v` and pulled at its top by `hog` in the half of each next to
/// the support between them, x mm from its face; `over` is the concrete over its stirrups.
struct Beam {
    b: f64,
    h: f64,
    free: f64,
    over: f64,
    runs: [Run; 2],
}

impl Beam {
    const WIDTH: f64 = 400.0;

    fn new(
        [b, h]: [f64; 2],
        free: f64,
        over: f64,
        v: impl Fn(f64) -> f64,
        hog: impl Fn(f64) -> f64,
    ) -> Beam {
        const STEP: f64 = 50.0;
        let half = Beam::WIDTH / 2.0;
        let runs = [false, true].map(|right| {
            let place = |i: i32| {
                let x = STEP * f64::from(i);
                let from = if right { x } else { free - x };
                let m = if from < free / 2.0 { hog(from) } else { 0.0 };
                let act = |lasts: bool, part: f64| Act {
                    lasts,
                    v: [0.0, v(from).max(0.0) * part],
                    m: [-m.max(0.0) * part, 0.0],
                    ..Act::default()
                };
                Place {
                    at: half + x,
                    strength: vec![act(false, 1.0), act(true, 0.8)],
                    long: vec![act(true, 0.6)],
                    full: vec![act(false, 0.8)],
                }
            };
            Run {
                id: "bem-1".into(),
                places: (0..=(free / STEP) as i32).map(place).collect(),
                free: vec![[half, half + free]],
                meets: Vec::new(),
            }
        });
        Beam {
            b,
            h,
            free,
            over,
            runs,
        }
    }

    fn line(&self) -> Line<'_> {
        let span = |run| Span {
            run,
            b: self.b,
            h: self.h,
            length: self.free + Beam::WIDTH,
            concrete: "B25",
            hung: Vec::new(),
            flight: None,
        };
        let support = Support {
            crossed: None,
            thick: 13.8,
            busy: false,
            bare: false,
            under: false,
            deep: f64::INFINITY,
            width: Beam::WIDTH,
            posts: None,
            studs: Default::default(),
        };
        Line {
            spans: self.runs.iter().map(span).collect(),
            supports: vec![support; 3],
            under: self.over,
            over: self.over,
            beside: self.over,
            thickest: f64::INFINITY,
            row: 50.0,
            lap: None,
        }
    }
}

/// A bar laid by itself, as the list of the bars of a house has it.
fn cut(yard: &mut Yard, d: i64, ties: bool, line: Vec<P3>, r: f64) -> Position {
    yard.lays = vec![Lay {
        part: "bem-1".into(),
        role: if ties { Role::Tie } else { Role::Bottom },
        d,
        ties,
        line,
        r,
        room: 0.0,
        start: 0.5,
        along: [0.0, 0.0, 1.0],
        places: vec![0.0],
    }];
    let hash = sikkatu_model::sha256_hex(b"");
    let list = listed(yard, &[11_700], &Alike::new());
    list.file(hash).positions.remove(0)
}

#[test]
fn detailing_hand_cases() {
    let r = norms().details();
    let shop = Shop::of(None, norms(), "A500", "A500").unwrap();
    let tie = tie();
    let judge = Judge {
        norms: norms(),
        rebar: "A500",
        tie: &tie,
        shop: &shop,
    };

    // The concrete over a stirrup and over what stands in it.
    let set = read("dt01");
    for part in set["parts"].as_array().unwrap() {
        let place = match part["place"].as_str().unwrap() {
            "dry" => r.cover.dry,
            "outdoor" => r.cover.outdoor,
            "ground" => r.cover.ground,
            other => panic!("{other}"),
        };
        let (d, tie) = (number(part, "/bar_mm"), number(part, "/tie_mm"));
        let stirrup = r.cover.over(place, tie, true);
        let main = r.cover.over(place, d, false).max(stirrup + tie);
        within_1(part, "/expected/cover_stirrup_mm", stirrup);
        within_1(part, "/expected/cover_main_mm", main);
    }

    // The most bars in a row, and the widest steps of stirrups: where the concrete alone does
    // not carry the shear force, and where it does.
    let set = read("dt02");
    let sides = ["/beam_mm/0", "/beam_mm/1"].map(|k| number(&set, k));
    let over = number(&set, "/cover_stirrup_mm");
    let beam = Beam::new(sides, 3000.0, over, |_| 0.0, |_| 0.0);
    let line = beam.line();
    let d = number(&set, "/bar_mm") as i64;
    let face = |n: u32| Face {
        corner: d,
        more: Row {
            n,
            d,
            ..Row::default()
        },
    };
    let one = |n: &u32| judge.rows(&line, sides[0], face(*n), false) == Some([*n, 0]);
    let most = 2 + (1..9).take_while(one).count() as u32;
    assert_eq!(f64::from(most), number(&set, "/expected/n_row_max"));
    let inner = sides[0] - 2.0 * (over + tie.d);
    let clear = (inner - f64::from(most) * d as f64) / f64::from(most - 1);
    within_1(&set, "/expected/clear_mm", clear);
    for (kn, at) in [(150.0, "s_support_mm"), (10.0, "s_span_mm")] {
        let beam = Beam::new(sides, 3000.0, over, |_| kn * 1e3, |_| 0.0);
        let line = beam.line();
        let ask = Asked {
            corners: [12; 2],
            beside: 50.0,
            a: over + tie.d + d as f64 / 2.0,
            hold: f64::INFINITY,
            times: 1.0,
        };
        let steps: Vec<i64> = (100..600).collect();
        let used = judge.by_steps(&line.ready()[0], &ask, &steps);
        let fits = used.iter().take_while(|u| u.iter().all(|v| v.is_finite()));
        within_1(&set, &format!("/expected/{at}"), 99.0 + fits.count() as f64);
    }

    // How far concrete holds a bar, and two bars side by side.
    let set = read("dt03");
    let d = number(&set, "/bar_mm");
    let whole = judge.whole_length(d, "B25");
    within_1(&set, "/expected/l_an0_mm", whole);
    let some = r.anchored(d, whole, number(&set, "/used"));
    within_1(&set, "/expected/l_an_mm", some);
    let set = read("dt04");
    let d = number(&set, "/bar_mm");
    let whole = judge.whole_length(d, "B25");
    within_1(&set, "/expected/l_lap_mm", r.lapped(d, whole, false));
    within_1(&set, "/expected/l_lap_all_mm", r.lapped(d, whole, true));

    // The least steel: at one face of a beam and of a slab, all round a column.
    let set = read("dt05");
    let of = |k: &str| number(&set, k);
    let beam = r.least.at(0.0) / 100.0 * of("/beam/b_mm") * of("/beam/h0_mm");
    within_1(&set, "/beam/expected/as_min_mm2", beam);
    let slab = r.least.at(0.0) / 100.0 * of("/slab/b_mm") * of("/slab/h0_mm");
    within_1(&set, "/slab/expected/as_min_mm2", slab);
    let b = of("/column/b_mm");
    let slender = of("/column/l0_mm") / (b / 12f64.sqrt());
    let column = r.least.all_round * r.least.at(slender) / 100.0 * b * b;
    within_1(&set, "/column/expected/as_min_mm2", column);

    // How far a bar over a support goes: to where those that go all along are enough, and on by
    // what a crack that leans shifts the pull.
    let set = read("dt06");
    let of = |k: &str| number(&set, k);
    let (free, q) = (of("/free_mm"), of("/q_kn_m"));
    let shear = |x: f64| q * (free / 2.0 - x);
    let pulls = |x: f64| q * (free * free / 12.0 - free * x / 2.0 + x * x / 2.0);
    let sides = [of("/beam_mm/0"), of("/beam_mm/1")];
    let beam = Beam::new(sides, free, of("/cover_stirrup_mm"), shear, pulls);
    let line = beam.line();
    let ties = Ties {
        dense: of("/step_mm") as i64,
        step: 200,
        zone: 1500.0,
        used: 1.0,
    };
    let d = of("/bar_mm") as i64;
    let top = judge
        .top(&line, &line.ready(), &[ties; 2], d, &[d])
        .unwrap();
    let more = &top.more[1][&d];
    assert_eq!(more.row.n, 2);
    // Its end is a multiple of 100 mm, the places looked at are 50 mm apart, and the largest
    // shear force before the place counts: longer than by hand, by no more than these.
    let long = more.reach - of("/expected/x_cut_mm");
    assert!((0.0..=220.0).contains(&long), "{} mm: {set}", more.reach);
    // Where a line that ends over the same support has no way down among them there are to be
    // none, and only thicker ones in the corners are enough (PR 5.4).
    let mut bare = beam.line();
    bare.supports[1].bare = true;
    let top = |d: i64| judge.top(&bare, &bare.ready(), &[ties; 2], d, &[d]);
    assert!(top(d).is_none());
    let thick = [20, 25, 32].into_iter().find_map(top).unwrap();
    assert!(thick.more[1].keys().eq([&0]), "{:?}", thick.more[1]);

    // Lengths along the middle of a bar with its corners round, and the sides of the list of
    // bent bars: between the bars of a stirrup, over the faces of the others.
    let mut yard = Yard::new(&tie, r, 0);
    let set = read("dt07");
    let of = |k: &str| number(&set, k);
    let inside = [of("/inside_mm/0"), of("/inside_mm/1")];
    let half = inside.map(|v| (v + tie.d) / 2.0);
    let round = yard.corner(of("/bar_mm") as i64);
    let ways = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let ring = yard.ring([0.0; 3], half, ways, round, (of("/end_mm"), false));
    let p = cut(&mut yard, 8, true, ring, round);
    assert_eq!(p.shape, BarShape::Ring);
    within_1(&set, "/expected/mandrel_mm", p.mandrel_mm.unwrap().0);
    within_1(&set, "/expected/length_mm", p.length_mm as f64);
    assert_eq!(p.sides_mm, inside.map(|v| v as i64));
    let set = read("dt08");
    let of = |k: &str| number(&set, k);
    let outside = [of("/outside_mm/0"), of("/outside_mm/1")];
    let d = of("/bar_mm");
    let [a, b] = outside.map(|v| v - d / 2.0);
    let line = vec![[0.0; 3], [a, 0.0, 0.0], [a, b, 0.0]];
    let round = radius(d, r.mandrel(d, true));
    let p = cut(&mut yard, d as i64, false, line, round);
    assert_eq!(p.shape, BarShape::Leg);
    within_1(&set, "/expected/mandrel_mm", p.mandrel_mm.unwrap().0);
    within_1(&set, "/expected/length_mm", p.length_mm as f64);
    // It is cut to a whole millimetre, and the leg takes what is over.
    let far = p.sides_mm.iter().zip(outside).map(|(a, b)| *a as f64 - b);
    assert!(
        far.fold(0.0f64, |m, v| m.max(v.abs())) <= 1.0,
        "{:?}",
        p.sides_mm
    );
}
