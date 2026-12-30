// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the bars of a beam lie and how its stirrups stand, on beams small enough to be counted
//! by hand (PR 5.2). Whole houses are in `xtask/tests/design_golden.rs`.

use sikkatu_design::acts::{Act, Place, Run};
use sikkatu_design::beam::{Asked, Face, Judge, Line, Posts, Row, Span, Support, Ties};
use sikkatu_design::practice::{Shop, TieBar};
use sikkatu_norms::package;

const CLASS: &str = "A400";

fn shop() -> Shop {
    Shop::of(None, package("sp-ru").unwrap(), CLASS, CLASS).unwrap()
}

fn tie() -> TieBar {
    TieBar {
        grade: "SR24".into(),
        class: "A240".into(),
        d: 9.0,
        ribbed: false,
        rsw: 164.9,
    }
}

/// A beam 3 m long between supports 300 mm wide, sheared by `kn` in all its places.
fn run(kn: f64) -> Run {
    let act = |lasts: bool| Act {
        lasts,
        v: [kn * 1e3; 2],
        ..Act::default()
    };
    let place = |i: i32| Place {
        at: 150.0 + 270.0 * f64::from(i),
        strength: vec![act(false), act(true)],
        long: vec![act(true)],
        full: vec![act(false)],
    };
    Run {
        id: "bem-1".into(),
        places: (0..=10).map(place).collect(),
        free: vec![[150.0, 2850.0]],
        meets: Vec::new(),
    }
}

fn line(run: &Run, b: f64, h: f64) -> Line<'_> {
    let support = Support {
        crossed: None,
        thick: 13.8,
        busy: false,
        bare: false,
        under: false,
        deep: f64::INFINITY,
        width: 300.0,
        posts: None,
        studs: Default::default(),
    };
    Line {
        spans: vec![Span {
            run,
            b,
            h,
            length: 3000.0,
            concrete: "B25",
            hung: Vec::new(),
            flight: None,
        }],
        supports: vec![support; 2],
        under: 40.0,
        over: 25.0,
        beside: 25.0,
        thickest: f64::INFINITY,
        row: 50.0,
        lap: None,
    }
}

/// In a beam 300 mm wide the corner bars of 20 mm stand 212 mm apart: three more fit between
/// them with 33 mm of concrete, a fourth would leave 22. What does not fit goes into a second
/// row, never one bar alone there. Where a bar of the column stands in the middle one bar goes
/// by beside it, and of three only two find room.
#[test]
fn rows_of_a_face() {
    let (norms, shop, tie) = (package("sp-ru").unwrap(), shop(), tie());
    let judge = Judge {
        norms,
        rebar: CLASS,
        tie: &tie,
        shop: &shop,
    };
    let run = run(10.0);
    let line = line(&run, 300.0, 500.0);
    // A column 400 mm wide with three bars 16 mm thick at a side.
    let column = Posts::new(3, [157.0, 8.6, 0.0]);
    let face = |n: u32, middle: bool| Face {
        corner: 20,
        more: Row {
            n,
            d: 20,
            posts: [middle.then_some(column), None, None, None, None],
        },
    };
    let rows = |n: u32, middle: bool| judge.rows(&line, 300.0, face(n, middle), true);
    assert_eq!(rows(0, false), Some([0, 0]));
    assert_eq!(rows(3, false), Some([3, 0]));
    assert_eq!(rows(4, false), Some([2, 2]));
    assert_eq!(rows(5, false), Some([3, 2]));
    // In a second row there is one at each side of the beam and a third one between them.
    assert_eq!(rows(1, true), Some([1, 0]));
    assert_eq!(rows(2, true), Some([2, 0]));
    assert_eq!(rows(3, true), Some([1, 2]));
    assert_eq!(rows(4, true), Some([2, 2]));

    // No farther aside than it has to: half of the two bars with their ribs, 19.4 mm.
    let places = judge.places(&line, 300.0, face(1, true), true).unwrap();
    let one = places[0][0].abs();
    assert!((18.9..=20.0).contains(&one), "{one}");

    // A second row that has to leave the sides of the stirrups comes nearer to the middle, as far
    // as its bars have 30 mm of concrete between them: 50 mm from one to the next. One in the
    // middle of three stands beside the bar of the column there, or they stay where they are.
    let nearer = |n: u32, middle: bool, far: f64| {
        let f = face(n, middle);
        let [_, second] = judge.places(&line, 300.0, f, true).unwrap();
        judge.nearer(f, true, &second, |v| v <= far)
    };
    let two = nearer(4, false, 80.0).unwrap();
    assert!(
        two[0] == -two[1] && (78.0..=80.0).contains(&two[1]),
        "{two:?}"
    );
    assert!(nearer(4, false, 26.0).is_some() && nearer(4, false, 24.0).is_none());
    let three = [-60.0, 0.0, 60.0];
    let of = |middle: bool| judge.nearer(face(3, middle), true, &three, |v| v <= 55.0);
    assert_eq!(of(false).map(|v| (v.len(), v[1])), Some((3, 0.0)));
    assert_eq!(of(true), None);
}

/// Where a close step is needed all along a span it has one step, and a pair of steps with
/// nothing between its zones is no choice: it would be counted as one kind more.
#[test]
fn one_step_where_the_zones_meet() {
    let (norms, shop, tie) = (package("sp-ru").unwrap(), shop(), tie());
    let judge = Judge {
        norms,
        rebar: CLASS,
        tie: &tie,
        shop: &shop,
    };
    let steps = [100, 200];
    let of = |kn: f64| {
        let run = run(kn);
        let line = line(&run, 200.0, 400.0);
        let ready = line.ready();
        let ask = Asked {
            a: 60.0,
            corners: [12; 2],
            beside: 50.0,
            hold: 240.0,
            times: 1.0,
        };
        let used = judge.by_steps(&ready[0], &ask, &steps);
        let pair = |d: usize, s: usize| {
            let one = |k: usize| (steps[k], used[k].as_slice());
            let said = [d, s].map(|k| used[k].as_slice());
            let found = judge.ties(&line, &ready[0], one(d), one(s), said);
            found.map(|(t, _)| (t.dense, t.step, t.zone))
        };
        [pair(0, 0), pair(0, 1), pair(1, 1)]
    };
    // The concrete alone carries 0.75 Rbt b h0 = 53.6 kN, 48.2 kN of what acts long: any step
    // will do, and the closer one near the supports goes a quarter of the span.
    let easy = [
        Some((100, 100, 0.0)),
        Some((100, 200, 700.0)),
        Some((200, 200, 0.0)),
    ];
    assert_eq!(of(30.0), easy);
    // More than that: at most half the depth, 170 mm, apart, and so all along the span.
    assert_eq!(of(60.0), [Some((100, 100, 0.0)), None, None]);
    assert_eq!(of(400.0), [None, None, None]);
}

/// A beam bent by `knm` in all its places, and what holds one of its faces with corners of 12 mm.
fn bent(knm: f64) -> Run {
    let mut out = run(10.0);
    for p in &mut out.places {
        let acts = p.strength.iter_mut().chain(&mut p.long).chain(&mut p.full);
        acts.for_each(|a| (a.m, a.m_long) = ([knm * 1e6; 2], [knm * 1e6; 2]));
    }
    out
}

const TIES: Ties = Ties {
    dense: 100,
    step: 100,
    zone: 0.0,
    used: 0.5,
};

/// A flight ends in a beam 400 mm deep and its bars come up through it where those along its
/// bottom lie: going 1.33 mm aside for each millimetre up, a bar 12 mm thick with its ribs keeps
/// (6.6 + 6.6) x sqrt(1 + 1.33 x 1.33) = 22 mm off another one, measured level (PR 5.4).
#[test]
fn bars_of_a_flight_come_up_through_a_beam() {
    let (norms, shop, tie) = (package("sp-ru").unwrap(), shop(), tie());
    let judge = Judge {
        norms,
        rebar: CLASS,
        tie: &tie,
        shop: &shop,
    };
    let run = bent(28.0);
    let places = |flight: Option<[f64; 2]>| {
        let mut line = line(&run, 250.0, 400.0);
        line.spans[0].flight = flight;
        let found = judge.bottom(&line, &line.ready(), &[TIES], 12, &[12]);
        let more = found.unwrap().more[0][&12].row;
        let face = Face { corner: 12, more };
        judge.places(&line, 250.0, face, false).unwrap()[0].clone()
    };
    assert_eq!(places(None), [0.0]);
    // The first row lies 40 + 9 + 6.6 mm up and a little more, in the corners of the stirrups: a
    // flight that comes through the underside 78 mm beside the axis is at the axis there.
    let one = places(Some([-78.0, 1.33]))[0].abs();
    assert!((18.0..=30.0).contains(&one), "{one}");
    // One that is not yet in the beam at the height of its two rows is in nobody's way.
    assert_eq!(places(Some([-250.0, 1.33])), [0.0]);
}

/// Studs of the roof all along a beam 200 mm wide, 40 mm on both sides of its axis: a piece of a
/// long bar in its corner goes on under the next one where there is room for two of them, 26.4 mm
/// with their ribs, for beside it is a stud (PR 5.4).
#[test]
fn a_lapped_bar_among_studs() {
    let (norms, shop, tie) = (package("sp-ru").unwrap(), shop(), tie());
    let judge = Judge {
        norms,
        rebar: CLASS,
        tie: &tie,
        shop: &shop,
    };
    let run = bent(-20.0);
    let holds = |lap: Option<f64>, studs: f64| {
        let mut line = line(&run, 200.0, 400.0);
        line.lap = lap;
        for s in &mut line.supports {
            s.studs[0] = Some(Posts::new(2, [studs, 6.0, 0.0]));
        }
        let found = judge.top(&line, &line.ready(), &[TIES], 12, &[12]);
        found.is_some()
    };
    // The bar is no longer than those of the shops.
    assert!(holds(None, 40.0));
    assert!(!holds(Some(20.0), 40.0));
    assert!(holds(Some(30.0), 40.0));
    // Studs at the axis leave a way beside the first piece.
    assert!(holds(Some(20.0), 0.0));
}
