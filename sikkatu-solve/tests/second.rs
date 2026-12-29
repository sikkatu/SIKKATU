// SPDX-License-Identifier: AGPL-3.0-or-later
//! A scheme as a model of suanPan and the way back from its answers (PR 4.5). suanPan itself
//! runs in CI (`cargo xtask second-check`, `.github/workflows/suanpan.yml`); here the text of a
//! small model, the loads at its joints, and the answers kept for `house-a`, under its loads and
//! pushed in its modes (PR 6.1).

use std::fs;
use std::path::Path;

use sikkatu_model::from_json_str;
use sikkatu_model::results::What;
use sikkatu_solve::deck::{
    allowed, at_joints, axial, bend, compare, down, model, pile, slab, Deck, NoAnswer, Objects,
    Pair,
};
use sikkatu_solve::house::House;
use sikkatu_solve::scheme::{cross, dot, Bar, Held, Plate, Put, Scheme, Spring, V3};
use sikkatu_solve::statics::Structure;
use sikkatu_solve::{analyse, analyse_twice};

fn tests_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

fn sample(name: &str) -> sikkatu_model::Project {
    let path = tests_dir().join(format!("fixtures/{name}/project.json"));
    let mut p = from_json_str(&fs::read_to_string(path).unwrap()).unwrap();
    p.loads = sikkatu_struct::build_loads(&p, 1).unwrap().0;
    p
}

/// A column on a pile that stands aside, a beam from its top to another pile, and a plate on
/// both.
fn small() -> Scheme {
    let bar = |a, b| Bar {
        joints: [a, b],
        e: 30000.0,
        g: 12500.0,
        area: 90000.0,
        iy: 7e8,
        iz: 6e8,
        it: 1e8,
    };
    let spring = |joint, arm| Spring {
        joint,
        arm,
        k: [5000.0, 5000.0, 80000.0],
    };
    Scheme {
        joints: vec![
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 3000.0],
            [4000.0, 0.0, 3000.0],
            [4000.0, 2000.0, 3000.0],
            [0.0, 2000.0, 3000.0],
        ],
        held: Vec::new(),
        bars: vec![bar(0, 1), bar(1, 2)],
        plates: vec![Plate {
            joints: [1, 2, 3, 4],
            t: 150.0,
            e: 30000.0,
            nu: 0.2,
        }],
        springs: vec![spring(0, [600.0, 0.0, 0.0]), spring(2, [0.0; 3])],
        cases: vec![
            vec![Put::Bar {
                bar: 1,
                from: 0.0,
                to: 4000.0,
                q: [[0.0, 0.0, -10.0]; 2],
            }],
            vec![Put::Plate {
                plate: 0,
                x: [0.0, 4000.0],
                y: [0.0, 2000.0],
                p: -0.004,
            }],
        ],
    }
}

/// The whole text of a model: the nodes in the order of the joints, then the points of the
/// springs (6; the second spring holds its joint itself, so 7 is not there) and the nodes that
/// stand still (8, 9). The column goes up, so the inertia for what shifts it along Y of the plan,
/// its own `iy`, comes first; of the beam it is `iz`. 40 kN of the beam come to its two ends,
/// 32 kN of the plate to its four corners.
#[test]
fn the_text_of_a_model() {
    let asked = Objects {
        joints: vec![1, 5],
        bars: vec![0],
        plates: vec![0],
    };
    let want = "\
# A house of Sikkatu for suanPan: every load at once. mm, N, MPa.
material Elastic2D 1 30000 0.2
material Elastic1D 2 300000000
material Elastic1D 3 5000
material Elastic1D 4 80000
section Rectangle3D 1 400 400 2
orientation B3DOSL 1 1 0 0
orientation B3DOSL 2 0 0 -1
orientation B3DL 3 0 0 -1
node 1 0 0 0
node 2 0 0 3000
node 3 4000 0 3000
node 4 4000 2000 3000
node 5 0 2000 3000
node 8 600 0 0
node 6 600 0 0
node 9 4000 0 3000
element EB31OS 1 1 2 30000 12500 90000 700000000 600000000 100000000 0 1
element EB31OS 2 2 3 30000 12500 90000 600000000 700000000 100000000 0 2
element SGCMS 3 2 3 4 5 1 150
element B31 4 1 6 1 3
element Joint 5 6 8 3 3 4
mass 6 8 0 1 2 3
element Joint 7 3 9 3 3 4
mass 8 9 0 1 2 3
fix 1 P 8 9
cload 1 0 -28000 U3 2
cload 2 0 -28000 U3 3
cload 3 0 -8000 U3 4
cload 4 0 -8000 U3 5
plainrecorder 1 Node U 2 6
plainrecorder 2 Element BEAMS 1
plainrecorder 3 Element S 3
step static 1 1
set ini_step_size 1
set fixed_step_size true
set symm_mat true
set band_mat true
set linear_system
converger RelIncreDisp 1 1E-10 10 0
analyze ignore-warning
save recorder 1 2 3
exit
";
    let got = model(&small(), &asked);
    for (g, w) in got.lines().zip(want.lines()) {
        assert_eq!(g, w);
    }
    assert_eq!(got.lines().count(), want.lines().count());
}

/// The loads of the samples at the joints weigh and turn a house as they do where they lie.
#[test]
fn loads_come_to_the_joints_whole() {
    let plus = |a: V3, b: V3| [0, 1, 2].map(|k| a[k] + b[k]);
    for name in ["house-a", "house-b"] {
        let p = sample(name);
        let norms = sikkatu_norms::package(p.meta.norm_package.as_str()).unwrap();
        let house = House::new(&p, norms, &norms.analysis().forces, 1).unwrap();
        let s = &house.scheme;
        let along = |bar: usize, at: f64| -> V3 {
            let [a, b] = s.bars[bar].joints.map(|j| s.joints[j]);
            let d = [0, 1, 2].map(|k| b[k] - a[k]);
            let l = d.iter().map(|v| v * v).sum::<f64>().sqrt();
            [0, 1, 2].map(|k| a[k] + d[k] * at / l)
        };
        let on = |plate: usize, x: f64, y: f64| -> V3 {
            plus(s.joints[s.plates[plate].joints[0]], [x, y, 0.0])
        };
        let (mut force, mut turn) = ([0.0; 3], [0.0; 3]);
        let mut add = |at: V3, f: V3| {
            force = plus(force, f);
            turn = plus(turn, cross(at, f));
        };
        for put in s.cases.iter().flatten() {
            match *put {
                Put::Joint { joint, f, .. } => add(s.joints[joint], f),
                Put::Bar { bar, from, to, q } => {
                    let half = |v: V3| v.map(|v| v * (to - from) / 2.0);
                    let third = (to - from) / 3.0;
                    add(along(bar, from + third), half(q[0]));
                    add(along(bar, to - third), half(q[1]));
                }
                Put::BarPoint { bar, at, f } => add(along(bar, at), f),
                Put::Plate { plate, x, y, .. } => {
                    let middle = on(plate, (x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0);
                    add(middle, put.sum());
                }
                Put::PlatePoint { plate, x, y, f } => add(on(plate, x, y), f),
            }
        }
        let (mut got, mut turns) = ([0.0; 3], [0.0; 3]);
        for (at, f) in s.joints.iter().zip(at_joints(s)) {
            let push = [f[0], f[1], f[2]];
            got = plus(got, push);
            turns = plus(turns, plus(cross(*at, push), [f[3], f[4], f[5]]));
        }
        for put in s.cases.iter().flatten() {
            if let Put::Joint { m, .. } = put {
                turn = plus(turn, *m);
            }
        }
        let kn = force[2].abs();
        assert!(kn > 1e6, "{name}: {force:?}");
        for k in 0..3 {
            assert!((got[k] - force[k]).abs() < 1e-9 * kn, "{name}: {got:?}");
            let apart = turns[k] - turn[k];
            assert!(apart.abs() < 1e-9 * kn * 1e4, "{name}: {turns:?} {turn:?}");
        }
    }
}

/// A cantilever of 3 m along X, along Y and upwards, pushed at its free end, by our analysis and
/// as `Element BEAMS` tells of it: `n`, then the moments its joints put on its ends about its
/// own z (first and second), its own y (first and second), torsion, warping. Its own axes come
/// from the rule of the orientation: `y` and `z` of the table.
#[test]
fn the_answers_of_a_bar_have_their_signs() {
    let push: V3 = [5e3, -7e3, -10e3];
    for (way, y, z) in [
        ([1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, 0.0, 1.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]),
    ] {
        // Held at its first joint, then at its second.
        for second in [false, true] {
            let mut s = small();
            s.joints = vec![[0.0; 3], way.map(|v: f64| 3000.0 * v)];
            s.bars.truncate(1);
            s.plates.clear();
            s.springs.clear();
            s.held = vec![Held {
                joint: usize::from(second),
                free: [true; 6],
            }];
            s.cases = vec![vec![Put::Joint {
                joint: usize::from(!second),
                f: push,
                m: [0.0; 3],
            }]];
            let structure = Structure::new(&s).unwrap();
            let at = if second { 3000.0 } else { 0.0 };
            let q = structure.section(&structure.solve(&s.cases[0]), 0, at);
            // The support answers for the push at the other end: about its own end the two and
            // the moment it gives make nothing.
            let arm = way.map(|v| if second { -3000.0 * v } else { 3000.0 * v });
            let m = cross(arm, push).map(|v| -v);
            let n = dot(push, way) * if second { -1.0 } else { 1.0 };
            let (mz, my) = (dot(m, z), dot(m, y));
            let row = match second {
                false => format!("{n} {mz} 0 {my} 0 0 0 0 0"),
                true => format!("{n} 0 {mz} 0 {my} 0 0 0 0"),
            };
            let mut asked = vec![axial(0, "bem-1", q.n / 1e3)];
            asked.extend(bend(&s, 0, "bem-1", second, [q.my / 1e6, q.mz / 1e6]));
            let deck = Deck::new(&s, asked);
            let pairs = deck.answers(&format!("R2-BEAMS1.txt 1 {row}\n")).unwrap();
            for p in &pairs {
                assert!((p.ours - p.theirs).abs() < 1e-6, "{way:?} {second}: {p:?}");
            }
            let bent = pairs.iter().filter(|p| p.theirs.abs() > 14.0).count();
            assert!(bent == 2, "{pairs:?}");
        }
    }
}

#[test]
fn the_answers_of_a_pile_and_a_plate() {
    let s = small();
    let rows = "\
R1-U3.txt 1 0 0 -2.5 0 0 0
R1-U6.txt 1 0 0 -1.5 0 0 0
";
    let asked = vec![
        down("bem-1", 2, 2.5),
        pile(&s, 0, "pil-1", 120.0),
        pile(&s, 1, "pil-2", 200.0),
    ];
    let deck = Deck::new(&s, asked);
    let files: Vec<&str> = deck.files().into_iter().collect();
    assert_eq!(files, ["R1-U3.txt", "R1-U6.txt"]);
    for p in deck.answers(rows).unwrap() {
        assert!((p.ours - p.theirs).abs() < 1e-9, "{p:?}");
    }

    // A moment of 6 kN·m per metre that stretches the bottom of the plate pulls it below the
    // middle: 12 M z / t³ at the distance z.
    let deck = Deck::new(&s, slab(&s, 0, "slb-1", [6.0, 0.0]).to_vec());
    let z = 0.6f64.sqrt() * 75.0;
    let stress = 12.0 * 6000.0 * z / (150.0 * 150.0 * 150.0);
    let mut row = vec![0.0; 60];
    (row[0], row[8]) = (stress, -stress);
    let row: Vec<String> = row.iter().map(|v| format!("{v:e}")).collect();
    let text = format!("R3-S3.txt 1 {}\n", row.join(" "));
    let pairs = deck.answers(&text).unwrap();
    assert!((pairs[0].theirs - 6.0).abs() < 1e-9 && pairs[1].theirs.abs() < 1e-9);
}

/// The answers kept for `house-a`: read from the files, they agree with ours; one that is not
/// there, is short or is no number is named.
#[test]
fn the_answers_for_a_sample() {
    let p = sample("house-a");
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str()).unwrap();
    let (a, decks) = analyse_twice(&p, norms).unwrap();
    let deck = decks.loads;
    assert_eq!(a.results, analyse(&p, norms).unwrap().results);
    let kept = fs::read_to_string(tests_dir().join("solve/house-a.suanpan.txt")).unwrap();
    let row = |file: &str| {
        let line = kept.lines().find(|l| l.split(' ').next() == Some(file))?;
        Some(format!("{}\n\n", line.split_once(' ')?.1))
    };
    let gathered = deck.gather(&mut |f| row(f)).unwrap();
    assert_eq!(gathered, kept);
    let pairs = deck.answers(&gathered).unwrap();
    let compared = compare(&pairs);
    let kinds: Vec<What> = compared.iter().map(|c| c.what).collect();
    assert_eq!(kinds, What::UNDER_LOADS);
    for c in &compared {
        assert!(c.agrees(), "{c:?}");
    }
    let piles = &compared[0];
    assert_eq!(piles.places as usize, p.structure.piles.len());
    assert!(piles.apart.0 < 0.1 && piles.largest.0 > 60.0, "{piles:?}");

    let first = *deck.files().iter().next().unwrap();
    let no = |e: Result<Vec<Pair>, NoAnswer>| e.unwrap_err().file;
    assert_eq!(deck.gather(&mut |_| None).unwrap_err().file, first);
    assert_eq!(
        deck.gather(&mut |_| Some("\n".into())).unwrap_err().file,
        first
    );
    assert_eq!(no(deck.answers("")), deck.asked[0].file);
    let asked = &deck.asked[0].file;
    for bad in ["1 2 3", "1 2 3 four 5 6 7", "1 2 3 nan 5 6 7"] {
        let text: String = kept
            .lines()
            .map(|l| match l.split_once(' ') {
                Some((f, _)) if f == asked => format!("{f} {bad}\n"),
                _ => format!("{l}\n"),
            })
            .collect();
        assert_eq!(&no(deck.answers(&text)), asked, "{bad}");
    }
}

/// A house pushed in its modes goes where they say: by our own statics of the loads as they stand
/// in the text for suanPan, and by the answers kept for `house-a`. One whose modes have
/// frequencies 2 % off does not.
#[test]
fn a_house_pushed_in_its_modes() {
    let p = sample("house-a");
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str()).unwrap();
    let deck = analyse_twice(&p, norms).unwrap().1.sways;
    let house = House::new(&p, norms, &norms.analysis().forces, 1).unwrap();
    // `cload TAG 0 N U1 NODE`, the nodes from 1.
    let puts: Vec<Put> = deck
        .text
        .lines()
        .filter_map(|l| l.strip_prefix("cload "))
        .map(|l| {
            let words: Vec<&str> = l.split(' ').collect();
            let axis = ["U1", "U2", "U3"].iter().position(|w| *w == words[3]);
            let mut f = [0.0; 3];
            f[axis.unwrap()] = words[2].parse().unwrap();
            let joint = words[4].parse::<usize>().unwrap() - 1;
            Put::Joint {
                joint,
                f,
                m: [0.0; 3],
            }
        })
        .collect();
    let goes = Structure::new(&house.scheme).unwrap().solve(&puts).shifts;
    let joint = |file: &str| -> usize {
        let of = |j: &usize| sikkatu_solve::deck::node_file(*j) == file;
        (0..house.scheme.joints.len()).find(of).unwrap()
    };
    let mut most = 0.0f64;
    for a in &deck.asked {
        assert_eq!((a.what, a.of.len(), a.of[0].1), (What::Sway, 1, 1.0));
        let there = goes[joint(&a.file)][a.of[0].0];
        assert!((there - a.ours).abs() < 1e-6, "{a:?}: {there}");
        most = most.max(a.ours.abs());
    }
    // Every column along X and along Y wherever a floor holds it, pushed by 1 m/s²: 15 mm.
    assert!(deck.asked.len() >= 6 * p.structure.columns.len());
    assert!((14.0..16.0).contains(&most), "{most}");

    let kept = fs::read_to_string(tests_dir().join("solve/house-a.sways.txt")).unwrap();
    let agrees = |by: f64| {
        let mut deck = deck.clone();
        deck.asked.iter_mut().for_each(|a| a.ours *= by);
        let c = compare(&deck.answers(&kept).unwrap());
        assert_eq!((c.len(), c[0].what), (1, What::Sway));
        c[0].agrees()
    };
    assert!(agrees(1.0));
    assert!(!agrees(1.0 / (1.02 * 1.02)) && !agrees(1.02 * 1.02));
}

#[test]
fn what_is_apart_and_what_is_nothing() {
    let pair = |id: &str, ours: f64, theirs: f64| Pair {
        what: What::Bend,
        id: id.to_string(),
        ours,
        theirs,
    };
    let of = |pairs: &[Pair]| compare(pairs).remove(0);
    // 5 % of the largest number may be apart, wherever it is.
    let c = of(&[pair("bem-1", 100.0, 100.0), pair("bem-2", -20.0, -24.9)]);
    assert_eq!((c.places, c.at.as_str()), (2, "bem-2"));
    assert_eq!((c.largest.0, c.allowed.0, c.apart.0), (100.0, 5.0, 4.9));
    assert!(c.agrees());
    let c = of(&[pair("bem-1", 100.0, 100.0), pair("bem-2", -20.0, -25.1)]);
    assert!(!c.agrees());
    // Another sign is no small thing, and half a kilonewton-metre is.
    assert!(!of(&[pair("bem-1", 10.0, -10.0)]).agrees());
    assert!(of(&[pair("bem-1", 0.2, 0.6)]).agrees());
    assert_eq!(allowed(What::Down, 3.0), 0.1);
    assert!(compare(&[]).is_empty());
}
