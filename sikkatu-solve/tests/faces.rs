// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the largest forces of a house are read (PR 4.6): at the faces of what holds a part,
//! where they do not depend on how fine the slabs are cut.

use std::fs;
use std::path::Path;

use sikkatu_model::results::{BarForces, SlabForces};
use sikkatu_model::{from_json_str, Project, Real};
use sikkatu_norms::{package, NormPackage};
use sikkatu_solve::faces::Met;
use sikkatu_solve::house::{House, RunKind};
use sikkatu_solve::{analyse, analyse_cut, Analysis};

fn norms() -> &'static dyn NormPackage {
    package("sp-ru").unwrap()
}

fn house(name: &str) -> Project {
    let path = format!("../tests/fixtures/{name}/project.json");
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap();
    let mut p = from_json_str(&text).unwrap();
    p.loads = sikkatu_struct::build_loads(&p, 1).unwrap().0;
    p
}

fn bar<'a>(a: &'a Analysis, id: &str) -> &'a BarForces {
    a.forces.bars.iter().find(|b| b.id == id).unwrap()
}

/// All the loads, without factors.
fn sum(rows: &[Vec<Real>], i: usize) -> f64 {
    rows.iter().map(|r| r[i].0).sum()
}

/// By the sizes of the model: columns of 300 x 300, beams 200 wide, 300 deep along X and 400
/// along Y; the column stands on a raft and goes through two floors up to the ridge.
#[test]
fn a_part_is_free_between_the_faces() {
    let p = house("house-b");
    let a = analyse(&p, norms()).unwrap();
    let free = |id: &str| -> Vec<[f64; 2]> {
        let all = bar(&a, id).free_mm.iter();
        all.map(|f| f.map(|v| v.0)).collect()
    };
    assert_eq!(free("bem-4"), [[150.0, 3450.0]]);
    let column = [[0.0, 2900.0], [3200.0, 6000.0], [6300.0, 7040.0]];
    assert_eq!(free("col-7"), column);
    // What is inside the beams is read nowhere: at a joint the side that is free counts.
    let col = bar(&a, "col-7");
    for (i, j) in col.places(false) {
        let at = col.at_mm[i].0;
        assert!(column.iter().any(|[a, b]| *a <= at && at <= *b), "{at}");
        assert_eq!(i, j, "nothing hands a column its load between the beams");
    }
    let above = col.at_mm.iter().rposition(|v| v.0 == 3200.0).unwrap();
    assert!(col.places(false).contains(&(above, above)));
    assert!(!col.places(false).contains(&(above - 1, above - 1)));
    assert!(col.places(true).contains(&(above - 1, above - 1)));
}

/// The rectangles over a beam, a column or a pile and the faces beside them, found once more
/// from the model.
#[test]
fn a_slab_is_looked_at_beside_what_holds_it() {
    let p = house("house-b");
    let house = House::new(&p, norms(), &norms().analysis().forces, 1).unwrap();
    let met = Met::new(&house);
    let raft = house.fields.iter().find(|f| f.raft).unwrap();
    let spots = met.spots(&house, raft);
    let size = |id: &sikkatu_model::SecId| {
        let s = p.lib.sections.iter().find(|s| &s.id == id).unwrap();
        s.b_mm.0 as f64 / 2.0
    };
    let mut bodies: Vec<[f64; 3]> = Vec::new();
    for r in house.runs.iter().filter(|r| r.kind == RunKind::Column) {
        let c = p.structure.columns.iter().find(|c| c.id.as_str() == r.id);
        let [x, y, _] = house.scheme.joints[r.joints[0]];
        bodies.push([x, y, size(&c.unwrap().section)]);
    }
    for q in &p.structure.piles {
        bodies.push([q.x_mm.0 as f64, q.y_mm.0 as f64, size(&q.section)]);
    }
    let inside = |x: f64, y: f64| {
        let mut all = bodies.iter();
        all.any(|[cx, cy, h]| (x - cx).abs() < h - 1e-6 && (y - cy).abs() < h - 1e-6)
    };
    let mut over = Vec::new();
    for (n, (i, j)) in raft.plates.keys().enumerate() {
        let (x, y) = (&raft.xs, &raft.ys);
        if inside((x[*i] + x[i + 1]) / 2.0, (y[*j] + y[j + 1]) / 2.0) {
            over.push(n);
        }
    }
    assert_eq!(spots.over, over);
    assert!(over.len() > 40 && spots.faces.len() > 100);
    for s in &spots.faces {
        assert!(!inside(s.at[0], s.at[1]), "{s:?}");
        let beside = bodies.iter().any(|[x, y, h]| {
            let (dx, dy) = ((s.at[0] - x).abs(), (s.at[1] - y).abs());
            ((dx - h).abs() < 1e-6 && dy <= *h) || ((dy - h).abs() < 1e-6 && dx <= *h)
        });
        assert!(beside, "{s:?}");
    }
}

/// Cut every rectangle into four: at the axis of a column and over the piles the numbers grow,
/// and would again and again; at the faces they stay.
#[test]
fn at_the_faces_the_mesh_does_not_matter() {
    let p = house("house-b");
    let (a, b) = (
        analyse(&p, norms()).unwrap(),
        analyse_cut(&p, norms(), 2).unwrap(),
    );
    assert!(b.results.scheme.unknowns > 3 * a.results.scheme.unknowns);
    // The shear of a beam: at the axis of its column, and at the face.
    let axis = |a: &Analysis| sum(&bar(a, "bem-4").vz, 0);
    let face = |a: &Analysis| {
        let b = bar(a, "bem-4");
        let (i, j) = b.places(false)[0];
        (sum(&b.vz, i) + sum(&b.vz, j)) / 2.0
    };
    assert!(axis(&b) > 1.25 * axis(&a), "{} {}", axis(&a), axis(&b));
    assert!((face(&b) - face(&a)).abs() < 0.08 * face(&a));
    // The raft in the middles of its rectangles, those over the piles with the rest, and as the
    // analysis reads it.
    let raft = |a: &Analysis| {
        let s: &SlabForces = a.forces.slabs.iter().find(|s| s.id == "ftg-1").unwrap();
        let middles = (0..s.cells.len()).map(|i| sum(&s.x, i));
        let r = a.results.slabs.iter().find(|s| s.id == "ftg-1").unwrap();
        (middles.fold(0.0, f64::max), r.bottom_knm_m.x.0)
    };
    let (coarse, fine) = (raft(&a), raft(&b));
    assert!(fine.0 > 1.4 * coarse.0, "{coarse:?} {fine:?}");
    assert!(
        (fine.1 - coarse.1).abs() < 0.05 * coarse.1,
        "{coarse:?} {fine:?}"
    );
}

/// The house of a U whose wings carry terraces (PR 5.7): their beams lie 170 mm under the floor at
/// 3200, 300 mm deep along X and 350 along Y, those of the hall beside them 500 and 400. All
/// columns begin at -650, 275 mm under the axis of the grade beams, the shallower of which are 450
/// deep. One at the corner of a wing ends with the wing at 3030 and is free up to 300 mm under
/// that; one between the wing and the hall is free up to the shallower of those of the hall, 400
/// under the floor, and from the floor to the shallower beam under the roof at 6400, 350 deep.
#[test]
fn a_column_beside_a_terrace() {
    let path = "../tests/rafters/b33.project.json";
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap();
    let mut p = from_json_str(&text).unwrap();
    p.loads = sikkatu_struct::build_loads(&p, 1).unwrap().0;
    let a = analyse(&p, norms()).unwrap();
    let free = |id: &str| -> Vec<[f64; 2]> {
        let all = bar(&a, id).free_mm.iter();
        all.map(|f| f.map(|v| v.0)).collect()
    };
    let up = |z: f64| z + 650.0;
    let corner = [[0.0, 50.0], [500.0, up(3030.0 - 300.0)]];
    assert_eq!(free("col-1"), corner);
    let through = [
        [0.0, 50.0],
        [500.0, up(3200.0 - 400.0)],
        [up(3200.0), up(6400.0 - 350.0)],
    ];
    assert_eq!(free("col-6"), through);
}
