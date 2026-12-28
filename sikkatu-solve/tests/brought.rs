// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a roof does to the frame under it (PR 5.4) against sums by hand: one foot in the middle of
//! a beam of `house-a`, that pushes, is lifted, or stands over nothing.

use std::path::Path;

use sikkatu_model::brought::{Brought, Ranges};
use sikkatu_model::rafters::{Brings, Foot, FootKind, RoofFrame, Together};
use sikkatu_model::results::{BarForces, Forces};
use sikkatu_model::{from_json_str, BeamKind, Project, Real};
use sikkatu_norms::package;
use sikkatu_solve::{analyse, brought, Unfit};

/// The beam along the lower eave of `house-a` between its first two columns, 200 x 300 mm: from x =
/// 3000 to 6000 at y = 4000, its top at 6200.
const BEAM: ([i64; 2], i64) = ([3000, 6000], 4000);

fn read(rel: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
    std::fs::read_to_string(dir.join(rel)).unwrap()
}

fn house() -> (Project, Forces) {
    let mut p: Project = from_json_str(&read("fixtures/house-a/project.json")).unwrap();
    p.loads = sikkatu_struct::build_loads(&p, 1).unwrap().0;
    let forces = analyse(&p, package("sp-ru").unwrap()).unwrap().forces;
    (p, forces)
}

/// The roof of the sample with these feet alone, their forces by cases and what comes together.
fn roof(at: &[[i64; 3]], cases: Vec<Vec<[f64; 3]>>, sums: Vec<Together>) -> RoofFrame {
    let mut f: RoofFrame = serde_json::from_str(&read("rafters/house-a.timber.json")).unwrap();
    let foot = |at: &[i64; 3]| Foot {
        at: *at,
        kind: FootKind::Plate,
        weight_kn: 0.0,
        most_kn: 0.0,
    };
    f.feet = at.iter().map(foot).collect();
    f.brings = Brings { cases, sums };
    f
}

fn sum(parts: &[(usize, f64)], lasts: bool, lifts: bool) -> Together {
    Together {
        parts: parts.to_vec(),
        lasts,
        lifts,
    }
}

/// The beam of the roof between these places.
fn beam(p: &Project, from: [i64; 2], to: [i64; 2]) -> String {
    let at = |id: &sikkatu_model::GrdId| {
        let g = p.grid.iter().find(|g| &g.id == id);
        g.unwrap().pos_mm.0
    };
    let is = |b: &&sikkatu_model::Beam| {
        let ends = [&b.a, &b.b].map(|n| [at(&n.x), at(&n.y)]);
        ends == [from, to] && b.kind == BeamKind::Roof
    };
    let mut beams = p.structure.beams.iter();
    beams.find(is).unwrap().id.to_string()
}

/// The one of the tests.
fn own(p: &Project) -> String {
    let ([x0, x1], y) = BEAM;
    beam(p, [x0, y], [x1, y])
}

fn does(p: &Project, forces: &Forces, f: &RoofFrame) -> Brought {
    let found = brought(p, package("sp-ru").unwrap(), f, forces);
    found.unwrap().unwrap()
}

/// A force at the places of a bar: of the two ends one is nought.
fn one(r: &[[Real; 2]]) -> Vec<f64> {
    r.iter().map(|[a, b]| a.0 + b.0).collect()
}

fn near(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() <= 0.03, "{what}: {got} for {want}");
}

/// The bar of the forces with this name, and how far its places are from the middle of the beam.
fn places<'f>(forces: &'f Forces, id: &str) -> (&'f BarForces, Vec<f64>) {
    let bar = forces.bars.iter().find(|b| b.id == id).unwrap();
    (bar, bar.at_mm.iter().map(|v| v.0 - 1500.0).collect())
}

/// 10 kN out of the house 50 mm over the middle of the beam, with 1.3 to them: in its level plane
/// the beam is bent as by a load in the middle of a span of 3 m, whatever holds its ends, and the
/// top is 200 mm over its axis.
#[test]
fn a_push_at_the_top_bends_a_beam_sideways_and_twists_it() {
    let (p, forces) = house();
    let push = vec![vec![[0.0, -10.0, 0.0]]];
    let f = roof(
        &[[4500, 4000, 6250]],
        push,
        vec![sum(&[(0, 1.3)], true, false)],
    );
    let all = does(&p, &forces, &f);
    assert_eq!(all.least.0, 1.0);
    let id = own(&p);
    let bar = all.of(&id).unwrap();
    let (_, at) = places(&forces, &id);
    let last = at.len() - 1;
    for (r, k) in [
        (&bar.all, 1.3),
        (&bar.lasts, 1.3),
        (&bar.full, 1.0),
        (&bar.long, 1.0),
    ] {
        let (m, v, t) = (one(&r.mz), one(&r.vy), one(&r.t));
        let middle: Vec<f64> = (0..=last).filter(|i| at[*i] == 0.0).map(|i| m[i]).collect();
        assert!(!middle.is_empty());
        let ends = (m[0] + m[last]) / 2.0;
        for q in middle {
            near((q - ends).abs(), k * 10.0 * 3.0 / 4.0, "bends sideways");
        }
        near((v[last] - v[0]).abs(), k * 10.0, "shears sideways");
        near((t[last] - t[0]).abs(), k * 10.0 * 0.2, "twists");
        // Nothing presses the beam down: it only follows its columns a little.
        let most = one(&r.my).iter().fold(0.0f64, |a, q| a.max(q.abs()));
        assert!(most < 0.05 * k * 10.0 * 3.0 / 4.0, "{most}");
    }
    // It goes down through the columns, all of it, at the foot of the lower storey.
    let feet = all.bars.iter().filter(|b| b.id.starts_with("col-"));
    let level: f64 = feet.map(|b| one(&b.all.vz)[0]).sum();
    near(level.abs(), 13.0, "at the feet of the columns");
    // None of it lifts the roof.
    assert_eq!(bar.lifts, nothing(&bar.lifts));
}

/// The same places with nothing at them.
fn nothing(r: &Ranges) -> Ranges {
    let none = |v: &Vec<[Real; 2]>| vec![[Real(0.0); 2]; v.len()];
    Ranges {
        n: none(&r.n),
        vy: none(&r.vy),
        vz: none(&r.vz),
        t: none(&r.t),
        my: none(&r.my),
        mz: none(&r.mz),
    }
}

/// Two walls pushed out alike: they are held by each other and nothing comes to the ground.
#[test]
fn pushes_in_balance_stay_in_the_frame() {
    let (p, forces) = house();
    let push = vec![vec![[0.0, -10.0, 0.0], [0.0, 10.0, 0.0]]];
    let feet = [[4500, 4000, 6250], [4500, 11_200, 6250]];
    let all = does(
        &p,
        &forces,
        &roof(&feet, push, vec![sum(&[(0, 1.0)], false, false)]),
    );
    let columns: Vec<_> = all
        .bars
        .iter()
        .filter(|b| b.id.starts_with("col-"))
        .collect();
    let level: f64 = columns.iter().map(|b| one(&b.all.vz)[0]).sum();
    near(level, 0.0, "at the feet of the columns");
    // The beams from wall to wall between them are pulled, a little more than that: the columns
    // under a wall hold the top of it from turning, and that pushes them out as well.
    let lines = [3000, 6000, 9600, 12_600];
    let pulled = |from: i64, to: i64| -> f64 {
        let ids = lines.map(|x| beam(&p, [x, from], [x, to]));
        let n = |id: &String| one(&all.of(id).unwrap().all.n)[0];
        ids.iter().map(n).sum()
    };
    let under = |ids: [u64; 4]| -> f64 {
        let ids = ids.map(|n| format!("col-{n}"));
        let top = |id: &String| *one(&all.of(id).unwrap().all.vz).last().unwrap();
        ids.iter().map(top).sum()
    };
    let (low, high) = (under([1, 2, 3, 4]), under([9, 10, 11, 12]));
    near(low + high, 0.0, "under the walls");
    assert!(low.abs() > 0.3 && low.abs() < 1.0, "{low}");
    near(pulled(4000, 7600) - low.abs(), 10.0, "between the walls");
    near(pulled(7600, 11_200) - low.abs(), 10.0, "between the walls");
    // It does not always lie there.
    assert_eq!(all.bars[0].lasts, nothing(&all.bars[0].lasts));
}

/// The wind lifts the roof by 20 kN more than nine tenths of its weight, 5 kN, and pushes with 4: all
/// of it counts, in both planes, and not among what the roof does when it rests.
#[test]
fn a_lifted_roof_pulls_its_beam_up() {
    let (p, forces) = house();
    let cases = vec![vec![[0.0, 0.0, -5.0]], vec![[0.0, 4.0, 20.0]]];
    let sums = vec![
        sum(&[(0, 1.1)], true, false),
        sum(&[(0, 0.9), (1, 1.4)], false, true),
    ];
    let all = does(&p, &forces, &roof(&[[4500, 4000, 6200]], cases, sums));
    assert_eq!(all.least.0, 0.9);
    let id = own(&p);
    let bar = all.of(&id).unwrap();
    let (_, at) = places(&forces, &id);
    let last = at.len() - 1;
    let middle = at.iter().position(|v| *v == 0.0).unwrap();
    let r = &bar.lifts;
    // One sum: its two ends are one number.
    let of = |v: &[[Real; 2]], i: usize| {
        assert_eq!(v[i][0], v[i][1]);
        v[i][0].0
    };
    let (up, aside) = (20.0 * 1.4 - 5.0 * 0.9, 4.0 * 1.4);
    let bent = |v: &[[Real; 2]]| of(v, middle) - (of(v, 0) + of(v, last)) / 2.0;
    // Above zero stretches its bottom.
    near(bent(&r.my), -up * 3.0 / 4.0, "up");
    near(bent(&r.mz).abs(), aside * 3.0 / 4.0, "sideways");
    near((of(&r.vz, last) - of(&r.vz, 0)).abs(), up, "shear");
    // At rest it only presses, and that is among the loads of the house.
    assert_eq!(bar.all, nothing(&bar.all));
}

/// Where a foot has no beam under it, and a frame of a roof made before it said what it brings.
#[test]
fn a_foot_beside_the_beams_is_said() {
    let (p, forces) = house();
    let norms = package("sp-ru").unwrap();
    let push = vec![vec![[0.0, -1.0, 0.0]]];
    let of = |at: [i64; 3]| {
        let f = roof(&[at], push.clone(), vec![sum(&[(0, 1.0)], true, false)]);
        brought(&p, norms, &f, &forces)
    };
    // On the edge of the beam, 100 mm from its axis; beside it; under its top; in a room.
    assert!(matches!(of([4500, 3900, 6200]), Ok(Some(_))));
    for at in [[4500, 3800, 6200], [4500, 4000, 6100], [4500, 5800, 6200]] {
        let Err(Unfit::Lost(ids)) = of(at) else {
            panic!("{at:?} stands on nothing");
        };
        assert_eq!(ids.len(), 1);
    }
    let old = roof(&[[4500, 4000, 6200]], Vec::new(), Vec::new());
    assert_eq!(brought(&p, norms, &old, &forces).unwrap(), None);
}
