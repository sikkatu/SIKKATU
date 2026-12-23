// SPDX-License-Identifier: AGPL-3.0-or-later
//! Problems with answers known by hand: beams, frames, springs, plates, a pile cap, a grid
//! whose main beam twists. Each test gives the formula beside the number it asks for.
//!
//! E = 30 000 N/mm² everywhere; section B is 300 by 500 mm, section K 400 by 400 mm.

use sikkatu_solve::scheme::{torsion_constant, Bar, Held, Plate, Put, Scheme, Spring, V3};
use sikkatu_solve::statics::{Solved, Structure};

const E: f64 = 30_000.0;
const G: f64 = E / 2.4;
const I_B: f64 = 300.0 * 500.0 * 500.0 * 500.0 / 12.0;
const I_K: f64 = 400.0 * 400.0 * 400.0 * 400.0 / 12.0;
const KN: f64 = 1e3;
const KNM: f64 = 1e6;

const FIXED: [bool; 6] = [true; 6];
/// A hinge of a beam along X that stays in its upright plane.
const HINGE: [bool; 6] = [true, true, true, true, false, true];
/// The same on rollers.
const ROLLER: [bool; 6] = [false, true, true, true, false, true];
/// What holds a plane frame in the plane of X and Z.
const PLANE: [bool; 6] = [false, true, false, true, false, true];

#[track_caller]
fn near(got: f64, want: f64, share: f64, what: &str) {
    assert!(
        (got - want).abs() <= share * want.abs(),
        "{what}: {got}, by hand {want}"
    );
}

fn b(joints: [usize; 2]) -> Bar {
    Bar::rectangle(joints, (300.0, 500.0), E, G, 1.0)
}

fn held(joint: usize, free: [bool; 6]) -> Held {
    Held { joint, free }
}

/// A beam along X with joints at `at` and supports, under `q` downwards along all of it.
fn beam(at: &[f64], supports: &[(usize, [bool; 6])], q: f64) -> Scheme {
    let mut s = Scheme {
        joints: at.iter().map(|x| [*x, 0.0, 0.0]).collect(),
        held: supports.iter().map(|(j, f)| held(*j, *f)).collect(),
        bars: (1..at.len()).map(|i| b([i - 1, i])).collect(),
        ..Scheme::default()
    };
    let load = (0..s.bars.len()).map(|bar| Put::Bar {
        bar,
        from: 0.0,
        to: at[bar + 1] - at[bar],
        q: [[0.0, 0.0, -q]; 2],
    });
    s.cases = vec![load.collect()];
    s
}

fn solved(s: &Scheme) -> (Structure<'_>, Solved) {
    let structure = Structure::new(s).expect("it stands");
    let answer = structure.solve(&s.cases[0]);
    assert!(answer.unrest < 1e-9, "unbalanced: {}", answer.unrest);
    (structure, answer)
}

/// The moment of a beam `x` from its start, by bars of any length; above zero it sags.
fn moment_at(structure: &Structure, s: &Solved, x: f64) -> f64 {
    let mut from = 0.0;
    for bar in 0..structure.scheme.bars.len() {
        let l = structure.length(bar);
        if x <= from + l {
            return structure.section(s, bar, x - from).my;
        }
        from += l;
    }
    panic!("beyond the beam");
}

#[test]
fn ref_01_a_cantilever() {
    let (l, p) = (3000.0, 10.0 * KN);
    let mut s = beam(&[0.0, l], &[(0, FIXED)], 0.0);
    s.cases = vec![vec![Put::Joint {
        joint: 1,
        f: [0.0, 0.0, -p],
        m: [0.0; 3],
    }]];
    let (structure, a) = solved(&s);
    let tip = p * l * l * l / (3.0 * E * I_B);
    near(tip, 0.960, 1e-9, "P L^3 / (3 E I)");
    near(-a.shifts[1][2], tip, 1e-9, "the tip");
    for part in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let c = structure.section(&a, 0, part * l);
        near(c.my - p * l, -p * l * (2.0 - part), 1e-9, "P (L - x)");
        near(c.vz, p, 1e-9, "P");
    }
    near(structure.reactions(&a)[0][2], p, 1e-9, "the support");
}

#[test]
fn ref_02_a_beam_on_two_supports() {
    let (l, q) = (6000.0, 10.0);
    // One bar and seven give the same: a bar is exact under a load along it.
    let sevenths: Vec<f64> = [0.0, 700.0, 1500.0, 3000.0, 3100.0, 4000.0, 5000.0, l].to_vec();
    for at in [vec![0.0, 3000.0, l], sevenths] {
        let last = at.len() - 1;
        let s = beam(&at, &[(0, HINGE), (last, ROLLER)], q);
        let (structure, a) = solved(&s);
        let mid = at.iter().position(|x| *x == 3000.0).unwrap();
        let sag = 5.0 * q * l * l * l * l / (384.0 * E * I_B);
        near(sag, 1.800, 1e-9, "5 q L^4 / (384 E I)");
        near(-a.shifts[mid][2], sag, 1e-9, "the middle");
        for x in [0.0, 1500.0, 3000.0, 4500.0, 6000.0] {
            let want = q * x * (l - x) / 2.0;
            let got = moment_at(&structure, &a, x);
            assert!((got - want).abs() < 1.0, "x {x}: {got}, by hand {want}");
        }
        for j in [0, last] {
            near(structure.reactions(&a)[j][2], 30.0 * KN, 1e-9, "q L / 2");
        }
    }
}

#[test]
fn ref_03_built_in_and_hinged() {
    let (l, q) = (6000.0, 10.0);
    let s = beam(&[0.0, 3000.0, l], &[(0, FIXED), (2, ROLLER)], q);
    let (structure, a) = solved(&s);
    near(
        -a.shifts[1][2],
        q * l * l * l * l / (192.0 * E * I_B),
        1e-9,
        "q L^4 / (192 E I)",
    );
    let r = structure.reactions(&a);
    near(r[0][2], 37.5 * KN, 1e-9, "5 q L / 8");
    near(r[2][2], 22.5 * KN, 1e-9, "3 q L / 8");
    near(
        moment_at(&structure, &a, 0.0),
        -45.0 * KNM,
        1e-9,
        "q L^2 / 8",
    );
    // The largest in the span, 3 L / 8 from the hinge.
    near(
        moment_at(&structure, &a, 5.0 * l / 8.0),
        25.3125 * KNM,
        1e-9,
        "9 q L^2 / 128",
    );
}

#[test]
fn ref_04_two_spans() {
    let (l, q) = (5000.0, 10.0);
    let s = beam(
        &[0.0, l, 2.0 * l],
        &[(0, HINGE), (1, ROLLER), (2, ROLLER)],
        q,
    );
    let (structure, a) = solved(&s);
    let r = structure.reactions(&a);
    for (j, want) in [(0, 18.75), (1, 62.5), (2, 18.75)] {
        near(r[j][2], want * KN, 1e-9, "3 q L / 8 and 10 q L / 8");
    }
    near(
        moment_at(&structure, &a, l),
        -31.25 * KNM,
        1e-9,
        "q L^2 / 8",
    );
    near(
        moment_at(&structure, &a, 3.0 * l / 8.0),
        17.578_125 * KNM,
        1e-9,
        "9 q L^2 / 128",
    );
}

#[test]
fn ref_05_a_portal() {
    let (h, l, p) = (3000.0, 6000.0, 20.0 * KN);
    let k400 = |joints| Bar::rectangle(joints, (400.0, 400.0), E, G, 1.0);
    let s = Scheme {
        joints: vec![[0.0; 3], [0.0, 0.0, h], [l, 0.0, h], [l, 0.0, 0.0]],
        held: vec![
            held(0, FIXED),
            held(3, FIXED),
            held(1, PLANE),
            held(2, PLANE),
        ],
        bars: vec![k400([0, 1]), b([1, 2]), k400([3, 2])],
        cases: vec![vec![Put::Joint {
            joint: 1,
            f: [p, 0.0, 0.0],
            m: [0.0; 3],
        }]],
        ..Scheme::default()
    };
    let (structure, a) = solved(&s);
    let k = (I_B / l) / (I_K / h);
    // By hand the bars do not get shorter; that is worth 1.4 %.
    let sway = p * h * h * h * (4.0 + 6.0 * k) / (24.0 * E * I_K * (1.0 + 6.0 * k));
    near(sway, 0.547, 1e-3, "the sway by hand");
    near(a.shifts[1][0], sway, 0.02, "the sway");
    let foot = p * h * (1.0 + 3.0 * k) / (2.0 * (1.0 + 6.0 * k));
    let head = p * h * 3.0 * k / (2.0 * (1.0 + 6.0 * k));
    for (bar, sign) in [(0, 1.0), (2, 1.0)] {
        // The section of an upright bar bends along X by its y.
        near(structure.section(&a, bar, 0.0).mz.abs(), foot, 0.02, "foot");
        near(structure.section(&a, bar, h).mz.abs(), head, 0.02, "head");
        let v = structure.section(&a, bar, h / 2.0).vy;
        near(sign * v, -p / 2.0, 0.02, "P / 2 in each");
    }
    let r = structure.reactions(&a);
    near(r[0][0] + r[3][0], -p, 1e-9, "both feet");
    near(r[0][2], -r[3][2], 1e-9, "the pair of forces of the feet");
}

#[test]
fn ref_06_a_column_on_springs() {
    let (h, n, push) = (3000.0, 400.0 * KN, 40.0 * KN);
    let s = Scheme {
        joints: vec![[0.0; 3], [0.0, 0.0, h]],
        // The foot may shift, not turn.
        held: vec![held(0, [false, true, false, true, true, true])],
        bars: vec![Bar::rectangle([0, 1], (400.0, 400.0), E, G, 1.0)],
        springs: vec![Spring {
            joint: 0,
            arm: [0.0; 3],
            k: [20.0 * KN, 0.0, 100.0 * KN],
        }],
        cases: vec![vec![Put::Joint {
            joint: 1,
            f: [push, 0.0, -n],
            m: [0.0; 3],
        }]],
        ..Scheme::default()
    };
    let (structure, a) = solved(&s);
    near(-a.shifts[1][2], 4.250, 1e-9, "N / k + N L / (E A)");
    near(a.shifts[1][0], 7.625, 1e-9, "H / k + H L^3 / (3 E I)");
    let press = structure.press(&a, 0);
    near(press[2], n, 1e-9, "the spring presses up");
    near(press[0], -push, 1e-9, "and back");
}

/// A square plate `side` by `side` in `n` by `n` rectangles, its edge held by `edge(x, y)`.
fn square(side: f64, n: usize, t: f64, nu: f64, edge: impl Fn(bool, bool) -> [bool; 6]) -> Scheme {
    let h = side / n as f64;
    let at = |i: usize, j: usize| j * (n + 1) + i;
    let mut s = Scheme::default();
    for j in 0..=n {
        for i in 0..=n {
            s.joints.push([i as f64 * h, j as f64 * h, 0.0]);
            let (x, y) = (i == 0 || i == n, j == 0 || j == n);
            if x || y {
                s.held.push(held(at(i, j), edge(x, y)));
            }
        }
    }
    let mut load = Vec::new();
    for j in 0..n {
        for i in 0..n {
            load.push(Put::Plate {
                plate: s.plates.len(),
                x: [0.0, h],
                y: [0.0, h],
                p: -0.01,
            });
            s.plates.push(Plate {
                joints: [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)],
                t,
                e: E,
                nu,
            });
        }
    }
    s.cases = vec![load];
    s
}

#[test]
fn ref_07_a_hinged_plate() {
    let (side, t, nu, q) = (4000.0, 100.0, 0.3, 0.01);
    let d = E * t * t * t / (12.0 * (1.0 - nu * nu));
    // An edge along Y may turn about Y only, one along X about X only.
    let edge = |x: bool, y: bool| [true, true, true, x, y, true];
    for n in [14, 20] {
        let s = square(side, n, t, nu, edge);
        let (structure, a) = solved(&s);
        let mid = (n + 1) * (n / 2) + n / 2;
        let sag = 0.00406 * q * side * side * side * side / d;
        near(-a.shifts[mid][2], sag, 0.01, "0.00406 q a^4 / D");
        let m = structure.moments(&a, n * (n / 2) + n / 2, -1.0, -1.0);
        for m in &m[..2] {
            near(*m, 0.0479 * q * side * side, 0.02, "0.0479 q a^2");
        }
        let held: f64 = structure.reactions(&a).iter().map(|r| r[2]).sum();
        near(held, q * side * side, 1e-9, "q a^2");
    }
}

#[test]
fn ref_08_a_plate_built_in() {
    let (side, t, nu, q) = (4000.0, 100.0, 0.3, 0.01);
    let d = E * t * t * t / (12.0 * (1.0 - nu * nu));
    let n = 14;
    let s = square(side, n, t, nu, |_, _| FIXED);
    let (structure, a) = solved(&s);
    let mid = (n + 1) * (n / 2) + n / 2;
    let sag = 0.00126 * q * side * side * side * side / d;
    near(-a.shifts[mid][2], sag, 0.02, "0.00126 q a^4 / D");
    let centre = structure.moments(&a, n * (n / 2) + n / 2, -1.0, -1.0);
    near(centre[0], 0.0231 * q * side * side, 0.03, "0.0231 q a^2");
    // The middle of the edge x = 0: the first plate of the row above the middle.
    let edge = structure.moments(&a, n * (n / 2), -1.0, -1.0);
    near(edge[0], -0.0513 * q * side * side, 0.03, "0.0513 q a^2");
}

#[test]
fn ref_09_a_cap_on_four_piles() {
    let k = [20.0 * KN, 20.0 * KN, 100.0 * KN];
    let piles = [
        (750.0, 750.0),
        (-750.0, 750.0),
        (-750.0, -750.0),
        (750.0, -750.0),
    ];
    let s = Scheme {
        joints: vec![[0.0; 3]],
        springs: piles
            .iter()
            .map(|(x, y)| Spring {
                joint: 0,
                arm: [*x, *y, 0.0],
                k,
            })
            .collect(),
        cases: vec![vec![Put::Joint {
            joint: 0,
            f: [80.0 * KN, 0.0, -800.0 * KN],
            m: [-200.0 * KNM, 0.0, 0.0],
        }]],
        ..Scheme::default()
    };
    let (structure, a) = solved(&s);
    near(-a.shifts[0][2], 2.0, 1e-9, "N / 4 k");
    near(-a.shifts[0][3], 8.888_889e-4, 1e-6, "M / (k sum y^2)");
    near(a.shifts[0][0], 1.0, 1e-9, "H / 4 k");
    for (i, (_, y)) in piles.iter().enumerate() {
        let want = if *y > 0.0 { 266.666_667 } else { 133.333_333 };
        let press = structure.press(&a, i);
        near(press[2], want * KN, 1e-6, "N / 4 and M y / sum y^2");
        near(press[0], -20.0 * KN, 1e-9, "H / 4");
    }
}

/// A slab on four beams and four columns: all that is laid on it comes to the feet.
#[test]
fn ref_10_a_table() {
    let (side, h, n) = (6000.0, 3000.0, 6);
    let mut s = square(side, n, 150.0, 0.2, |_, _| [false; 6]);
    s.held.clear();
    let at = |i: usize, j: usize| j * (n + 1) + i;
    for k in 0..n {
        for (a, z) in [
            (at(k, 0), at(k + 1, 0)),
            (at(k, n), at(k + 1, n)),
            (at(0, k), at(0, k + 1)),
            (at(n, k), at(n, k + 1)),
        ] {
            s.bars.push(b([a, z]));
        }
    }
    for corner in [at(0, 0), at(n, 0), at(n, n), at(0, n)] {
        let top = s.joints[corner];
        s.joints.push([top[0], top[1], -h]);
        let foot = s.joints.len() - 1;
        s.held.push(held(foot, FIXED));
        s.bars
            .push(Bar::rectangle([foot, corner], (400.0, 400.0), E, G, 1.0));
    }
    let (structure, a) = solved(&s);
    let r = structure.reactions(&a);
    let feet: Vec<&[f64; 6]> = r.iter().skip((n + 1) * (n + 1)).collect();
    let all = 0.01 * side * side;
    for foot in &feet {
        near(foot[2], all / 4.0, 1e-9, "a quarter each");
    }
    // The feet push outwards against each other.
    let sum = |c: usize| feet.iter().map(|r| r[c]).sum::<f64>();
    assert!(sum(0).abs() < 1e-6 && sum(1).abs() < 1e-6);
    assert!(feet[0][0] > 0.0 && feet[1][0] < 0.0);
}

/// A cross beam on the middle of a main beam that is built in at both ends: the main one
/// twists, and its torsion is what bends the end of the cross beam.
#[test]
fn ref_11_a_grid_whose_main_beam_twists() {
    let (half, span, p) = (3000.0, 4000.0, 100.0 * KN);
    for share in [1.0, 0.1] {
        let bar = |joints| Bar::rectangle(joints, (300.0, 500.0), E, G, share);
        let s = Scheme {
            joints: vec![
                [-half, 0.0, 0.0],
                [0.0; 3],
                [half, 0.0, 0.0],
                [0.0, span, 0.0],
            ],
            held: vec![held(0, FIXED), held(2, FIXED), held(3, FIXED)],
            bars: vec![bar([0, 1]), bar([1, 2]), bar([1, 3])],
            cases: vec![vec![Put::Joint {
                joint: 1,
                f: [0.0, 0.0, -p],
                m: [0.0; 3],
            }]],
            ..Scheme::default()
        };
        let (structure, a) = solved(&s);
        let ei = E * I_B;
        let gj = G * torsion_constant(300.0, 500.0) * share;
        let k11 = 24.0 * ei / (half * half * half) + 12.0 * ei / (span * span * span);
        let k12 = 6.0 * ei / (span * span);
        let k22 = 4.0 * ei / span + 2.0 * gj / half;
        let w = p * k22 / (k11 * k22 - k12 * k12);
        let turn = k12 * w / k22;
        near(-a.shifts[1][2], w, 1e-9, "the settlement of the joint");
        near(a.shifts[1][3], turn, 1e-9, "its turn");
        let torsion = gj / half * turn;
        near(
            structure.section(&a, 0, 0.0).t.abs(),
            torsion,
            1e-9,
            "torsion",
        );
        near(
            structure.section(&a, 2, 0.0).my.abs(),
            2.0 * torsion,
            1e-9,
            "the end of the cross beam",
        );
    }
}

/// However its joints move together, nothing in a bar or a plate resists; and a frame turned
/// round gives the same forces.
#[test]
fn moving_as_one_costs_nothing() {
    let along: [V3; 5] = [
        [2000.0, 0.0, 0.0],
        [0.0, 1500.0, 0.0],
        [0.0, 0.0, 3000.0],
        [0.0, 0.0, -3000.0],
        [1000.0, 2000.0, 2000.0],
    ];
    for d in along {
        let bar = b([0, 1]);
        let k = sikkatu_solve::bar::Placed::new(&bar, [0.0; 3], d).stiffness();
        for c in 0..6 {
            let mut one = [0.0; 6];
            one[c] = 1.0;
            let far = sikkatu_solve::statics::shift_of(&one, d);
            let mut u = [0.0; 12];
            u[..6].copy_from_slice(&one);
            u[6..9].copy_from_slice(&far);
            u[9..].copy_from_slice(&one[3..]);
            for (r, row) in k.iter().enumerate() {
                let f: f64 = row.iter().zip(&u).map(|(k, u)| k * u).sum();
                let scale = row.iter().zip(&u).map(|(k, u)| (k * u).abs()).sum::<f64>();
                assert!(f.abs() <= 1e-9 * scale.max(1.0), "{d:?} {c} {r}: {f}");
            }
        }
    }
    let sheet = sikkatu_solve::plate::Sheet::new(700.0, 400.0, 150.0, E, 0.2);
    let k = sheet.stiffness();
    let corners = [[0.0, 0.0], [700.0, 0.0], [700.0, 400.0], [0.0, 400.0]];
    for c in 0..6 {
        let mut one = [0.0; 6];
        one[c] = 1.0;
        let mut u = [0.0; 24];
        for (u, at) in u.as_chunks_mut::<6>().0.iter_mut().zip(corners) {
            u[..3].copy_from_slice(&sikkatu_solve::statics::shift_of(&one, [at[0], at[1], 0.0]));
            u[3..].copy_from_slice(&one[3..]);
        }
        for (r, row) in k.iter().enumerate() {
            let f: f64 = row.iter().zip(&u).map(|(k, u)| k * u).sum();
            let scale = row.iter().zip(&u).map(|(k, u)| (k * u).abs()).sum::<f64>();
            assert!(f.abs() <= 1e-9 * scale.max(1.0), "plate {c} {r}: {f}");
            for (s, other) in k.iter().enumerate() {
                // The matrix is the same both ways, in shares of what stands on its diagonal.
                let whole = (row[r] * other[s]).sqrt();
                assert!((row[s] - other[r]).abs() <= 1e-12 * whole, "{r} {s}");
            }
        }
    }
}

/// A plate bent evenly has the same moment at every point: its shapes hold every parabola.
#[test]
fn an_even_bend_is_exact() {
    let (a, b, t, nu) = (700.0, 400.0, 150.0, 0.2);
    let sheet = sikkatu_solve::plate::Sheet::new(a, b, t, E, nu);
    // w = (x^2 / r1 + y^2 / r2) / 2 + x y / r3
    let (c1, c2, c3) = (1e-7, -3e-7, 2e-7);
    let mut u = [0.0; 24];
    for (u, (x, y)) in
        u.as_chunks_mut::<6>()
            .0
            .iter_mut()
            .zip([(0.0, 0.0), (a, 0.0), (a, b), (0.0, b)])
    {
        u[2] = (c1 * x * x + c2 * y * y) / 2.0 + c3 * x * y;
        u[3] = c2 * y + c3 * x;
        u[4] = -(c1 * x + c3 * y);
    }
    let d = E * t * t * t / 12.0 / (1.0 - nu * nu);
    for (xi, eta) in [(0.0, 0.0), (-1.0, 1.0), (0.3, -0.7)] {
        let m = sheet.moments(&u, xi, eta);
        near(m[0], d * (c1 + nu * c2), 1e-9, "across X");
        near(m[1], d * (c2 + nu * c1), 1e-9, "across Y");
        near(m[2], d * (1.0 - nu) * c3, 1e-9, "twisting");
    }
}

/// A load at any place of a bar or a plate is all there, with its lever.
#[test]
fn loads_come_whole_to_the_joints() {
    let sheet = sikkatu_solve::plate::Sheet::new(700.0, 400.0, 150.0, E, 0.2);
    let corners = [(0.0, 0.0), (700.0, 0.0), (700.0, 400.0), (0.0, 400.0)];
    let lever = |f: &[f64; 24]| {
        let mut out = [0.0; 3];
        for (f, (x, y)) in f.as_chunks::<6>().0.iter().zip(corners) {
            out[0] += f[2];
            out[1] += f[2] * y + f[3];
            out[2] += -f[2] * x + f[4];
        }
        out
    };
    let mut f = [0.0; 24];
    sheet.put_point(200.0, 330.0, [0.0, 0.0, -10.0], &mut f);
    let l = lever(&f);
    for (got, want) in l.iter().zip([-10.0, -3300.0, 2000.0]) {
        near(*got, want, 1e-9, "a point");
    }
    let mut f = [0.0; 24];
    sheet.put_pressure([100.0, 300.0], [0.0, 50.0], -0.002, &mut f);
    let l = lever(&f);
    for (got, want) in l.iter().zip([-20.0, -500.0, 4000.0]) {
        near(*got, want, 1e-9, "a pressure");
    }
}

/// Loads at the very ends of a beam go into its supports whole and shear nothing between them;
/// one at a joint in the middle shears the bars on its both sides.
#[test]
fn loads_on_the_ends_of_a_beam() {
    let (l, p) = (6000.0, 10.0 * KN);
    let mut s = beam(&[0.0, 3000.0, l], &[(0, HINGE), (2, ROLLER)], 0.0);
    let at = |bar: usize, at: f64, times: f64| Put::BarPoint {
        bar,
        at,
        f: [0.0, 0.0, -p * times],
    };
    s.cases = vec![vec![at(0, 0.0, 3.0), at(1, 3000.0, 5.0), at(1, 0.0, 1.0)]];
    let (structure, a) = solved(&s);
    let r = structure.reactions(&a);
    near(r[0][2], 3.5 * p, 1e-9, "3 P + P / 2");
    near(r[2][2], 5.5 * p, 1e-9, "5 P + P / 2");
    for (bar, x, want) in [
        (0, 0.0, 0.5),
        (0, 3000.0, 0.5),
        (1, 0.0, -0.5),
        (1, 3000.0, -0.5),
    ] {
        near(structure.section(&a, bar, x).vz, want * p, 1e-9, "P / 2");
    }
    near(
        moment_at(&structure, &a, 3000.0),
        15.0 * KNM,
        1e-9,
        "P L / 4",
    );
}
