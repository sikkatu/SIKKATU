// SPDX-License-Identifier: AGPL-3.0-or-later
//! The forms of free vibration (PR 6.1) of structures whose forms are known by a formula: a
//! column with a weight on it, a frame of two storeys, a cap on four piles, a beam and a plate;
//! and what must not matter: which of two forms of one frequency comes first, the sign of a form,
//! the order of the joints.

use sikkatu_solve::modes::{Form, Forms, NoMass};
use sikkatu_solve::scheme::{Bar, Held, Plate, Scheme, Spring};
use sikkatu_solve::statics::Structure;

const E: f64 = 30_000.0;
const PI: f64 = std::f64::consts::PI;

fn near(got: f64, want: f64, share: f64) {
    let far = (got - want).abs();
    assert!(far <= share * want.abs().max(1e-12), "{got}, not {want}");
}

fn forms(s: &Scheme, mass: &[f64], count: usize) -> Forms {
    let f = Structure::new(s).unwrap().forms(mass, count).unwrap();
    assert_eq!(f.missed, 0);
    // Each is a form: what the structure pushes back with moves the masses, and together the
    // squares of the shifts times the masses make one.
    let structure = Structure::new(s).unwrap();
    for form in &f.forms {
        let back = structure.taken(&form.shifts);
        let most = back.iter().flatten().fold(0.0f64, |m, v| m.max(v.abs()));
        let one: f64 = form
            .shifts
            .iter()
            .zip(mass)
            .map(|(s, m)| m * (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]))
            .sum();
        near(one, 1.0, 1e-9);
        for (j, (back, s)) in back.iter().zip(&form.shifts).enumerate() {
            // What a support holds does not move at all.
            for k in (0..3).filter(|k| s[*k] != 0.0) {
                let moves = form.square * mass[j] * s[k];
                assert!((back[k] - moves).abs() < 1e-6 * most, "{j}: {back:?} {s:?}");
            }
        }
    }
    f
}

/// The participation of a form along an axis, t^½.
fn gamma(form: &Form, mass: &[f64], axis: usize) -> f64 {
    form.shifts.iter().zip(mass).map(|(s, m)| m * s[axis]).sum()
}

fn column(side: f64, height: f64) -> Scheme {
    Scheme {
        joints: vec![[0.0; 3], [0.0, 0.0, 3000.0]],
        held: vec![Held {
            joint: 0,
            free: [true; 6],
        }],
        bars: vec![Bar::rectangle([0, 1], (side, height), E, 0.4 * E, 1.0)],
        ..Scheme::default()
    }
}

/// A column 300 x 500 mm and 3 m high with 2 t on it, its side of 300 mm along X: by
/// `sqrt(3EI/(mL³))/2π` and `sqrt(EA/(mL))/2π`, all of the mass in each along its own axis.
#[test]
fn a_weight_on_a_column() {
    let mass = [0.0, 2.0];
    let f = forms(&column(300.0, 500.0), &mass, 12);
    assert!(f.all && f.forms.len() == 3);
    for (i, want) in [6.8916, 11.4860, 137.8322].into_iter().enumerate() {
        near(f.forms[i].hz(), want, 1e-5);
        for k in 0..3 {
            let g = gamma(&f.forms[i], &mass, k);
            let whole = if i == k { 2.0 } else { 0.0 };
            assert!((g * g - whole).abs() < 1e-9, "{i} {k}: {g}");
        }
    }
    near(f.moved(&mass, 0), 2.0, 1e-12);
}

/// Two storeys of 3 m that only shift along X, 20 t at each, 56 889 N/mm between two of them:
/// `w² = k/m (3 -+ √5)/2`; the upper floor goes 1.618 of the lower one, then -0.618.
#[test]
fn two_storeys_by_hand() {
    let mut s = column(400.0, 800.0);
    s.joints.push([0.0, 0.0, 6000.0]);
    s.bars.push(Bar {
        joints: [1, 2],
        ..s.bars[0]
    });
    s.held.extend([1, 2].map(|joint| Held {
        joint,
        free: [false, true, true, true, true, true],
    }));
    let mass = [0.0, 20.0, 20.0];
    let f = forms(&s, &mass, 12).forms;
    assert_eq!(f.len(), 2);
    let golden = (1.0 + 5.0f64.sqrt()) / 2.0;
    for (form, hz, g, up) in [
        (&f[0], 5.246, 6.155, golden),
        (&f[1], 13.734, 1.453, 1.0 - golden),
    ] {
        near(form.hz(), hz, 1e-4);
        near(gamma(form, &mass, 0).abs(), g, 2e-4);
        near(form.shifts[2][0] / form.shifts[1][0], up, 1e-9);
    }
    // 94.72 % and 5.28 % of 40 t.
    let first = gamma(&f[0], &mass, 0);
    near(first * first, 0.947214 * 40.0, 1e-6);
    // Of the first the top goes the farthest, of the second the floor under it: above zero.
    assert!(f[0].shifts[2][0] > 0.0 && f[1].shifts[1][0] > 0.0);
}

/// A cap of 10 t on four piles 1.5 m apart, 20 kN/mm sideways and 100 kN/mm down each.
#[test]
fn a_cap_on_four_piles() {
    let pile = |x: f64, y: f64| Spring {
        joint: 0,
        arm: [750.0 * x, 750.0 * y, 0.0],
        k: [20e3, 20e3, 100e3],
    };
    let s = Scheme {
        joints: vec![[0.0; 3]],
        springs: vec![
            pile(-1.0, -1.0),
            pile(1.0, -1.0),
            pile(1.0, 1.0),
            pile(-1.0, 1.0),
        ],
        ..Scheme::default()
    };
    let f = forms(&s, &[10.0], 12).forms;
    let hz: Vec<f64> = f.iter().map(Form::hz).collect();
    assert_eq!(hz.len(), 3);
    near(hz[0], 14.2353, 1e-5);
    near(hz[1], 14.2353, 1e-5);
    near(hz[2], 31.8310, 1e-5);
}

/// A column 400 x 400 mm bends alike along X and along Y, 9.4902 Hz. Of all the pairs of forms
/// with that frequency the one along the axes is given.
#[test]
fn a_square_column_sways_along_the_axes() {
    let mass = [0.0, 2.0];
    let f = forms(&column(400.0, 400.0), &mass, 1);
    // One was asked for; the other has the same frequency.
    assert_eq!(f.forms.len(), 2);
    for (i, form) in f.forms.iter().enumerate() {
        near(form.hz(), 9.4902, 1e-5);
        for k in 0..3 {
            let want = if i == k { 2.0f64.sqrt() } else { 0.0 };
            assert!((gamma(form, &mass, k) - want).abs() < 1e-9, "{i} {k}");
        }
    }
}

/// Four such columns that have nothing to do with each other: eight forms of one frequency, and
/// one start finds one of them. All the mass along X is in the first, all along Y in the second.
#[test]
fn eight_forms_of_one_frequency() {
    let one = column(400.0, 400.0);
    let mut s = Scheme::default();
    let mut mass = Vec::new();
    for i in 0..4 {
        let from = 2 * i;
        let at = [5000.0 * (i % 2) as f64, 5000.0 * (i / 2) as f64];
        s.joints
            .extend(one.joints.iter().map(|j| [at[0], at[1], j[2]]));
        s.held.push(Held {
            joint: from,
            free: [true; 6],
        });
        s.bars.push(Bar {
            joints: [from, from + 1],
            ..one.bars[0]
        });
        mass.extend([0.0, 2.0]);
    }
    let f = forms(&s, &mass, 3).forms;
    assert_eq!(f.len(), 8);
    for (i, form) in f.iter().enumerate() {
        near(form.hz(), 9.4902, 1e-5);
        for k in 0..2 {
            let want = if i == k { 8.0 } else { 0.0 };
            let g = gamma(form, &mass, k);
            assert!((g * g - want).abs() < 1e-6, "{i} {k}: {g}");
        }
    }
    // All of them: the four that go up and down come last.
    let all = forms(&s, &mass, 12);
    assert!(all.all && all.forms.len() == 12);
    near(all.forms[11].hz(), 142.3525, 1e-5);
}

/// A beam of 6 m on two supports that bends upright: `n² π/2 sqrt(EI/(mL⁴))`.
#[test]
fn a_beam_between_two_supports() {
    let n = 40;
    let long = 6000.0;
    let bar = Bar::rectangle([0, 1], (300.0, 500.0), E, 0.4 * E, 1.0);
    let step = long / n as f64;
    let s = Scheme {
        joints: (0..=n).map(|i| [step * i as f64, 0.0, 0.0]).collect(),
        held: (0..=n)
            .map(|joint| Held {
                joint,
                free: [true, true, joint == 0 || joint == n, true, false, true],
            })
            .collect(),
        bars: (0..n)
            .map(|i| Bar {
                joints: [i, i + 1],
                ..bar
            })
            .collect(),
        ..Scheme::default()
    };
    // 0.375 t/m.
    let per_mm = 0.375e-3;
    let mass: Vec<f64> = (0..=n)
        .map(|i| per_mm * step * if i == 0 || i == n { 0.5 } else { 1.0 })
        .collect();
    let f = forms(&s, &mass, 6).forms;
    let base = (E * bar.iy / (per_mm * long * long * long * long)).sqrt() * PI / 2.0;
    for (i, form) in f.iter().take(6).enumerate() {
        let k = (i + 1) as f64;
        near(form.hz(), k * k * base, 5e-5);
    }
}

/// A plate 6 x 4 m held along its edges: `π/2 (m²/a² + n²/b²) sqrt(D/m)`.
fn plate() -> (Scheme, Vec<f64>, impl Fn(f64, f64) -> f64) {
    let (a, b, t, nu) = (6000.0, 4000.0, 140.0, 0.2);
    let (nx, ny) = (20, 14);
    let (dx, dy) = (a / nx as f64, b / ny as f64);
    let at = |i: usize, j: usize| j * (nx + 1) + i;
    let mut s = Scheme::default();
    let mut mass = Vec::new();
    let per_mm2 = 0.35e-6;
    for j in 0..=ny {
        for i in 0..=nx {
            s.joints.push([dx * i as f64, dy * j as f64, 0.0]);
            let (on_x, on_y) = (i == 0 || i == nx, j == 0 || j == ny);
            // An edge is held up and does not turn along itself.
            s.held.push(Held {
                joint: at(i, j),
                free: [true, true, on_x || on_y, on_x, on_y, true],
            });
            let half = |edge: bool| if edge { 0.5 } else { 1.0 };
            mass.push(per_mm2 * dx * dy * half(on_x) * half(on_y));
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            s.plates.push(Plate {
                joints: [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)],
                t,
                e: E,
                nu,
            });
        }
    }
    let stiff = E * t * t * t / 12.0 / (1.0 - nu * nu);
    let hz = move |m: f64, n: f64| {
        PI / 2.0 * (m * m / (a * a) + n * n / (b * b)) * (stiff / per_mm2).sqrt()
    };
    (s, mass, hz)
}

#[test]
fn a_plate_on_its_edges() {
    let (s, mass, hz) = plate();
    let mut want: Vec<f64> = (1..6)
        .flat_map(|m| (1..6).map(move |n| (m, n)))
        .map(|(m, n)| hz(f64::from(m), f64::from(n)))
        .collect();
    want.sort_by(f64::total_cmp);
    let f = forms(&s, &mass, 8).forms;
    for (form, want) in f.iter().zip(want) {
        near(form.hz(), want, 0.012);
    }
}

/// A square house: a slab 6 x 6 m of 25.2 t on four columns 300 x 300 mm and 3 m high. It sways
/// alike along X and along Y, so two forms have one frequency: none of them is lost, they are
/// given along the axes, and the third turns the house. A column bends as one between a hinge
/// and one between two clamps at the most.
#[test]
fn a_square_house_sways_alike_both_ways() {
    let n = 6;
    let at = |i: usize, j: usize| j * (n + 1) + i;
    let (mut s, mut mass) = (Scheme::default(), Vec::new());
    for j in 0..=n {
        for i in 0..=n {
            s.joints.push([1e3 * i as f64, 1e3 * j as f64, 3000.0]);
            let half = |k: usize| if k == 0 || k == n { 0.5 } else { 1.0 };
            mass.push(0.7 * half(i) * half(j));
        }
    }
    for j in 0..n {
        for i in 0..n {
            s.plates.push(Plate {
                joints: [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)],
                t: 200.0,
                e: E,
                nu: 0.2,
            });
        }
    }
    for head in [at(0, 0), at(n, 0), at(n, n), at(0, n)] {
        let foot = s.joints.len();
        let [x, y, _] = s.joints[head];
        s.joints.push([x, y, 0.0]);
        mass.push(0.0);
        s.held.push(Held {
            joint: foot,
            free: [true; 6],
        });
        let bar = Bar::rectangle([foot, head], (300.0, 300.0), E, 0.4 * E, 1.0);
        s.bars.push(bar);
    }
    let whole: f64 = mass.iter().sum();
    near(whole, 25.2, 1e-12);
    // One was asked for.
    let f = forms(&s, &mass, 1).forms;
    assert_eq!(f.len(), 2);
    near(f[0].square, f[1].square, 1e-9);
    let bends = 300.0f64 * 300.0 * 300.0 * 300.0 / 12.0 * E / (3000.0 * 3000.0 * 3000.0);
    let least = 4.0 * 3.0 * bends / whole;
    assert!(f[0].square > least && f[0].square < 4.0 * least);
    let three = forms(&s, &mass, 3).forms;
    for (i, form) in three.iter().enumerate() {
        for axis in 0..2 {
            let g = gamma(form, &mass, axis);
            let part = g * g / whole;
            let right = if i == axis { part > 0.99 } else { part < 1e-9 };
            assert!(right, "form {i}, axis {axis}: {part}");
        }
    }
    assert!(three.len() == 3 && three[2].square > f[0].square);
}

/// The joints counted the other way round, and every start another one with them: the same forms.
#[test]
fn the_order_of_the_joints_does_not_matter() {
    let (s, mass, _) = plate();
    let last = s.joints.len() - 1;
    let mut back = s.clone();
    back.joints.reverse();
    back.held.iter_mut().for_each(|h| h.joint = last - h.joint);
    let turn = |p: &mut Plate| p.joints = p.joints.map(|j| last - j);
    back.plates.iter_mut().for_each(turn);
    let turned: Vec<f64> = mass.iter().rev().copied().collect();
    let (one, two) = (forms(&s, &mass, 6), forms(&back, &turned, 6));
    assert_eq!(one.forms.len(), two.forms.len());
    for (a, b) in one.forms.iter().zip(&two.forms) {
        near(a.square, b.square, 1e-10);
        // Of two shifts as large the first is above zero, and the first is another one now.
        let (x, y) = (&a.shifts[last / 2 + 3], &b.shifts[last - last / 2 - 3]);
        assert!(
            (x[2].abs() - y[2].abs()).abs()
                < 1e-6 * a.shifts.iter().fold(0.0, |m, s| s[2].abs().max(m))
        );
    }
}

#[test]
fn nothing_heavy_sways() {
    let s = column(300.0, 500.0);
    let none = Structure::new(&s).unwrap().forms(&[5.0, 0.0], 12);
    // The foot has a weight and cannot move.
    assert_eq!(none.err(), Some(NoMass));
}
