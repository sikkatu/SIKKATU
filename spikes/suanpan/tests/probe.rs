// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tests of the probe that need no suanPan: hand numbers against the reference tasks,
//! recorder and log parsing, HDF5 reading of fixtures written by libhdf5 the way suanPan
//! writes its recorders, and the models themselves.

use std::path::{Path, PathBuf};

use s_suanpan_probe::h5::{self, Reader};
use s_suanpan_probe::{
    b31_point, fmt_num, hand, lobatto6, models, parse_eigen_log, parse_raw_ascii,
    significant_digits, Check, Run,
};

fn close(a: f64, b: f64, rel: f64) -> bool {
    ((a - b) / b).abs() <= rel
}

#[test]
fn hand_numbers_match_the_reference_tasks() {
    // ref-01..ref-12 as stated in the task table, at their printed precision.
    assert!(close(hand::ref01::tip_deflection(), 0.960, 5e-4));
    assert!(close(hand::ref01::moment(0.0), 30.0e6, 1e-12));
    assert!(close(hand::ref02::mid_deflection(), 1.800, 5e-4));
    assert!(close(hand::ref02::moment(3000.0), 45.0e6, 1e-12));
    assert!(close(hand::ref02::reaction(), 30_000.0, 1e-12));
    assert!(close(hand::ref05::k(), 0.7324, 1e-4));
    assert!(close(hand::ref05::sway(), 0.547, 1e-3));
    assert!(close(hand::ref05::base_moment(), 17.78e6, 5e-4));
    assert!(close(hand::ref05::top_moment(), 12.22e6, 5e-4));
    assert!(close(hand::ref06::settlement(), 4.250, 1e-12));
    assert!(close(hand::ref06::sway(), 7.625, 1e-12));
    assert!(close(hand::ref09::settlement(), 2.000, 1e-12));
    assert!(close(hand::ref09::rotation(), 8.889e-4, 1e-4));
    assert!(close(hand::ref09::reaction_high(), 266_667.0, 2e-6));
    assert!(close(hand::ref09::reaction_low(), 133_333.0, 3e-6));
    assert!(close(hand::ref09::sway(), 1.000, 1e-12));
    let f = hand::ref09::frequencies();
    assert!(close(f[0], 14.2353, 1e-5) && close(f[1], 14.2353, 1e-5));
    assert!(close(f[2], 31.8310, 1e-5));
    assert!(close(hand::raft::reaction_high(), 141_666.7, 1e-6));
    assert!(close(hand::raft::reaction_low(), 108_333.3, 1e-6));
    let f = hand::ref11::frequencies();
    assert!(close(f[0], 6.892, 2e-4));
    assert!(close(f[1], 11.486, 1e-4));
    assert!(close(f[2], 137.83, 1e-4));
    assert!(close(hand::ref12::k(), 56_889.0, 1e-5));
    let f = hand::ref12::frequencies();
    assert!(close(f[0], 5.246, 2e-4));
    assert!(close(f[1], 13.734, 1e-4));
    let g = hand::ref12::participation();
    assert!(close(g[0], 6.155, 1e-4));
    assert!(close(g[1], 1.453, 3e-4));
    let m = hand::ref12::effective_masses();
    assert!(close(m[0], 37.889, 1e-4));
    assert!(close(m[1], 2.111, 3e-4));
    assert!(close(m[0] + m[1], 40.0, 1e-12));
}

#[test]
fn lumped_load_error() {
    // Mid-span deflection with lumped nodal loads: 5% low at 4 sub-elements, 0.31% at 16.
    let exact = hand::ref02::mid_deflection();
    assert!(close(
        hand::ref02::mid_deflection_lumped(4),
        0.95 * exact,
        1e-12
    ));
    assert!(close(
        hand::ref02::mid_deflection_lumped(16),
        0.996875 * exact,
        1e-12
    ));
}

#[test]
fn lobatto_points() {
    let p = lobatto6(750.0);
    assert_eq!(p[0], 0.0);
    assert!((p[5] - 750.0).abs() < 1e-12);
    for k in 0..6 {
        assert!((p[k] + p[5 - k] - 750.0).abs() < 1e-9);
    }
    assert!(close(
        p[1],
        750.0 * (1.0 - 0.765_055_323_929_464_7) / 2.0,
        1e-12
    ));
}

#[test]
fn raw_ascii_and_recorder() {
    // Armadillo raw_ascii as suanPan's plain recorders write it: time first.
    let text = "   0.5000000000000000e+00  -4.8000000000000004e-01   1.0e+00\n   1.0000000000000000e+00  -9.6000000000000008e-01   2.0e+00\n";
    let rows = parse_raw_ascii(text).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1], vec![1.0, -0.960_000_000_000_000_1, 2.0]);
    assert!(parse_raw_ascii("1.0 abc\n").is_err());

    let dir = scratch("recorder");
    std::fs::write(dir.join("R1-U5.txt"), text).unwrap();
    std::fs::write(dir.join("R2-RF1.txt"), "1 2 3\n").unwrap();
    let run = Run {
        name: "t".into(),
        work: dir.clone(),
        code: Some(0),
        stdout: "warning: something\nok\n".into(),
        stderr: String::new(),
        seconds: 0.0,
    };
    assert_eq!(
        run.recorder("R1-U5.txt").unwrap(),
        vec![-0.960_000_000_000_000_1, 2.0]
    );
    assert_eq!(
        run.recorder_files(),
        vec!["R1-U5.txt".to_string(), "R2-RF1.txt".to_string()]
    );
    assert!(run.recorder("R9-U1.txt").is_err());
    assert_eq!(run.problems(5), vec!["warning: something".to_string()]);
}

#[test]
fn b31_rows() {
    let row: Vec<f64> = (0..18).map(f64::from).collect();
    assert_eq!(b31_point(&row, 0), Some([0.0, 1.0, 2.0]));
    assert_eq!(b31_point(&row, 5), Some([15.0, 16.0, 17.0]));
    assert_eq!(b31_point(&row, 6), None);
}

#[test]
fn eigen_log() {
    // `peek eigenvalue` prints an Armadillo column vector under its title.
    let log = "+---+\nEigenvalues:\n   1.8752e+03\n   5.2087e+03\n   7.5000e+05\n\nnext\n";
    let (v, d) = parse_eigen_log(log);
    assert_eq!(v, vec![1875.2, 5208.7, 750_000.0]);
    assert_eq!(d, 5);
    let (v, d) = parse_eigen_log("Eigenvalues:\n  0.3820\n  2.6180\n");
    assert_eq!(v, vec![0.382, 2.618]);
    assert_eq!(d, 4);
    assert_eq!(parse_eigen_log("nothing").0, Vec::<f64>::new());
    // A blank line from suanPan's message thread inside the block.
    let (v, _) = parse_eigen_log("Eigenvalues:\n   1.0e+00\n\n   2.0e+00\nnext\n   3.0\n");
    assert_eq!(v, vec![1.0, 2.0]);
    assert_eq!(significant_digits("1.234567e+05"), 7);
    assert_eq!(significant_digits("0.0098"), 2);
}

#[test]
fn checks_and_numbers() {
    let c = Check::new("2", "x", Some(0.9612), 0.960, 0.005);
    assert!(c.pass());
    let c = Check::new("2", "x", Some(0.97), 0.960, 0.005);
    assert!(!c.pass());
    let c = Check::new("2", "x", None, 0.960, 0.005);
    assert!(!c.pass());
    let c = Check::new("2", "x", Some(1e5), 0.0, 0.005).scale(3e7);
    assert!(c.pass());
    assert_eq!(fmt_num(0.96), "0.960000");
    assert_eq!(fmt_num(30_000_000.0), "3.00000e7");
    assert_eq!(fmt_num(0.0), "0");
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("s-suanpan-probe-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn hdf5_modal_fixture_every_reader() {
    let readers = h5::readers();
    let mut seen = Vec::new();
    for r in &readers {
        let rd: &dyn Reader = r.as_ref();
        let m = h5::read_modal(rd, &fixture("R1-Modal.h5")).unwrap();
        assert_eq!(
            m.frequency,
            vec![6.891906, 11.486510, 137.830120],
            "{}",
            rd.name()
        );
        assert_eq!(m.directions.len(), 3);
        assert_eq!(m.directions["U2"].0, vec![20.0, 21.0, 22.0]);
        assert_eq!(m.directions["U3"].1, vec![300.0, 301.0, 302.0]);
        assert_eq!(m.shapes.len(), 3);
        assert_eq!(
            m.shapes[1][&5],
            vec![2050.0, 2051.0, 2052.0, 2053.0, 2054.0, 2055.0]
        );
        seen.push(m);
    }
    for w in seen.windows(2) {
        assert_eq!(w[0], w[1]);
    }
}

#[test]
fn hdf5_modal_force_fixture() {
    for r in &h5::readers() {
        let rd: &dyn Reader = r.as_ref();
        let f = h5::read_modal_force(rd, &fixture("R2-ModalForce.h5")).unwrap();
        assert_eq!(f.len(), 3, "{}", rd.name());
        let (nodes, elems) = &f[2];
        assert_eq!(nodes.len(), 5);
        assert_eq!(elems.len(), 4);
        assert_eq!(nodes[&1][0], 6010.0);
        assert_eq!(elems[&4].len(), 12);
        assert_eq!(elems[&4][11], 9080.0 + 11.0);
        let (groups, sets) = rd.list(&fixture("R2-ModalForce.h5"), "Mode 1").unwrap();
        assert_eq!(groups, vec!["Elements".to_string(), "Nodes".to_string()]);
        assert!(sets.is_empty());
    }
}

#[test]
fn hdf5_eigenvalue_fixture() {
    for r in &h5::readers() {
        let rd: &dyn Reader = r.as_ref();
        let l = h5::read_eigenvalues(rd, &fixture("Eigenvalue.h5")).unwrap();
        assert_eq!(l.len(), 3);
        let f0 = l[0].sqrt() / (2.0 * std::f64::consts::PI);
        assert!(close(f0, 6.891906, 1e-12), "{}", rd.name());
        let shape = rd
            .read(&fixture("Eigenvalue.h5"), "Eigenvalue 2/N3")
            .unwrap();
        assert_eq!(shape, vec![8030.0, 8031.0, 8032.0, 8033.0, 8034.0, 8035.0]);
    }
}

#[test]
fn committed_models_are_complete() {
    for (name, text) in [
        ("ref-01", models::REF01),
        ("ref-02", models::REF02),
        ("ref-02-n4", models::REF02_N4),
        ("ref-02-cons", models::REF02_CONS),
        ("ref-05", models::REF05),
        ("ref-06", models::REF06),
        ("springs-joint", models::SPRINGS_JOINT),
        ("ref-09", models::REF09),
        ("ref-09-stiff", models::REF09_STIFF),
        ("ref-09-stiff-modal", models::REF09_STIFF_MODAL),
        ("raft-column", models::RAFT),
        ("ref-11", models::REF11),
        ("ref-12", models::REF12),
        ("ref-12-truss", models::REF12_TRUSS),
        ("ref-12-single", models::REF12_SINGLE),
        ("house", models::HOUSE),
    ] {
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        assert!(lines[0].starts_with("# SPDX-License-Identifier"), "{name}");
        assert_eq!(*lines.last().unwrap(), "exit", "{name}");
        // `analyze` alone refuses to run after any warning; the warnings stay in the log.
        assert!(lines.contains(&"analyze ignore-warning"), "{name}");
        assert!(
            lines.iter().any(|l| l.starts_with("save recorder")),
            "{name}"
        );
        // Every recorder is saved.
        let tags: Vec<&str> = lines
            .iter()
            .filter(|l| l.starts_with("plainrecorder ") || l.starts_with("hdf5recorder "))
            .map(|l| l.split_whitespace().nth(1).unwrap())
            .collect();
        let saved: Vec<&str> = lines
            .iter()
            .find(|l| l.starts_with("save recorder"))
            .unwrap()
            .split_whitespace()
            .skip(2)
            .collect();
        assert_eq!(tags, saved, "{name}");
        // Tags are unique within each of suanPan's numberings: nodes; elements (a `mass` is an
        // element); constraints (`fix`, `fix2`, `mpc`); loads (`cload`, `lineudl3d`).
        let spaces: [&[(&str, usize)]; 4] = [
            &[("node ", 1)],
            &[("element ", 2), ("mass ", 1)],
            &[("fix ", 1), ("fix2 ", 1), ("mpc ", 1)],
            &[("cload ", 1), ("lineudl3d ", 1)],
        ];
        for space in spaces {
            let mut seen = std::collections::BTreeSet::new();
            for (kind, pos) in space {
                for l in lines.iter().filter(|l| l.starts_with(kind)) {
                    let tag = l.split_whitespace().nth(*pos).unwrap();
                    assert!(
                        seen.insert(tag.to_string()),
                        "{name}: tag {tag} used twice ({kind})"
                    );
                }
            }
        }
    }
}

#[test]
fn ref_02_has_sixteen_elements_and_the_mid_node() {
    let n = models::REF02
        .lines()
        .filter(|l| l.starts_with("element B31 "))
        .count();
    assert_eq!(n, 16);
    assert!(models::REF02.contains("node 9 3000 0 0"));
    assert!(models::REF02.contains("plainrecorder 1 Node U 9"));
}

#[test]
fn generated_models() {
    let t = models::sign_case(&models::TIP_LOADS[4], -1.0);
    assert!(t.contains("cload 1 0 -10000000 UR2 5"));
    assert!(t.trim_end().ends_with("exit"));
    let s = models::spring_case("Spring01", 'Y');
    assert!(s.contains("element Spring01 1 1 2 1"));
    assert!(s.contains("cload 1 0 1000 U2 2"));
    assert!(!s.contains("fix 3 U2 2"));
    assert!(models::spring_case("Spring02", 'Z').contains("fix 3 U2 2"));
}

fn all_models() -> Vec<(&'static str, &'static str)> {
    vec![
        ("ref-01", models::REF01),
        ("ref-02", models::REF02),
        ("ref-02-n4", models::REF02_N4),
        ("ref-02-cons", models::REF02_CONS),
        ("ref-05", models::REF05),
        ("ref-06", models::REF06),
        ("springs-joint", models::SPRINGS_JOINT),
        ("ref-09", models::REF09),
        ("ref-09-stiff", models::REF09_STIFF),
        ("ref-09-stiff-modal", models::REF09_STIFF_MODAL),
        ("raft-column", models::RAFT),
        ("ref-11", models::REF11),
        ("ref-12", models::REF12),
        ("ref-12-truss", models::REF12_TRUSS),
        ("ref-12-single", models::REF12_SINGLE),
        ("house", models::HOUSE),
    ]
}

/// A Joint gives its nodes no DOF labels, so `fix`, `cload` and `mpc` cannot find the DOFs of
/// a node that only Joints touch: such a node needs another element or a (zero) mass.
#[test]
fn every_joint_node_has_labelled_dofs() {
    for (name, text) in all_models() {
        let mut joint_nodes = std::collections::BTreeSet::new();
        let mut labelled = std::collections::BTreeSet::new();
        for l in text.lines() {
            let w: Vec<&str> = l.split_whitespace().collect();
            match (w.first().copied(), w.get(1).copied()) {
                (Some("element"), Some("Joint")) => {
                    joint_nodes.insert(w[3]);
                    joint_nodes.insert(w[4]);
                }
                (Some("element"), Some(kind)) => {
                    let nodes = match kind {
                        "S4" => 4,
                        _ => 2,
                    };
                    for n in &w[3..3 + nodes] {
                        labelled.insert(*n);
                    }
                }
                (Some("mass"), Some(_)) => {
                    labelled.insert(w[2]);
                }
                _ => {}
            }
        }
        for n in joint_nodes {
            assert!(
                labelled.contains(n),
                "{name}: node {n} is touched by Joints only"
            );
        }
    }
}

/// B3DL applies the matrix whose columns are the local axes to global vectors as it is;
/// that is right only when the matrix is symmetric. Every B31 of the committed models keeps it
/// symmetric (the axes table of the probe measures the other case), and every EB31OS too: B3DOSL
/// takes its matrix from B3DL.
#[test]
fn every_b31_has_a_symmetric_b3dl_matrix() {
    fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }
    fn unit(a: [f64; 3]) -> [f64; 3] {
        let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        [a[0] / n, a[1] / n, a[2] / n]
    }
    for (name, text) in all_models() {
        let mut nodes = std::collections::BTreeMap::new();
        let mut orient = std::collections::BTreeMap::new();
        for l in text.lines() {
            let w: Vec<&str> = l.split_whitespace().collect();
            if w.first() == Some(&"node") {
                let c: Vec<f64> = w[2..5].iter().map(|x| x.parse().unwrap()).collect();
                nodes.insert(w[1].to_string(), [c[0], c[1], c[2]]);
            }
            if w.first() == Some(&"orientation") {
                let c: Vec<f64> = w[3..6].iter().map(|x| x.parse().unwrap()).collect();
                orient.insert(w[2].to_string(), [c[0], c[1], c[2]]);
            }
        }
        for l in text.lines() {
            let w: Vec<&str> = l.split_whitespace().collect();
            let at = match (w.first().copied(), w.get(1).copied()) {
                (Some("element"), Some("B31")) => 6,
                (Some("element"), Some("EB31OS")) => 12,
                _ => continue,
            };
            let (a, b) = (nodes[w[3]], nodes[w[4]]);
            let v = orient[w[at]];
            let x = unit([b[0] - a[0], b[1] - a[1], b[2] - a[2]]);
            let y = unit(cross(v, x));
            let z = unit(cross(x, y));
            // columns x, y, z: entry (i, j) is axis j, component i
            let m = [x, y, z];
            for (i, j) in [(0, 1), (0, 2), (1, 2)] {
                assert!(
                    (m[j][i] - m[i][j]).abs() < 1e-12,
                    "{name}: element {} has a non-symmetric B3DL matrix",
                    w[2]
                );
            }
        }
    }
}

#[test]
fn axes_and_old_build() {
    let t = models::axis_case(&models::AXIS_CASES[2]);
    assert!(t.contains("node 5 0 3000 0"));
    assert!(t.contains("orientation B3DL 1 0 0 -1"));
    assert!(t.contains("cload 1 0 10000 U3 5"));
    let t = models::axis_case(&models::AXIS_CASES[8]);
    assert!(t.contains("node 2 250 500 500"));
    assert!(t.contains("node 5 1000 2000 2000"));
    let stripped = models::without_modal_recorders(models::REF11);
    assert!(!stripped
        .lines()
        .any(|l| l.starts_with("hdf5recorder") && l.contains("Modal")));
    assert!(stripped.contains("hdf5recorder 3 Eigen"));
    assert!(stripped.trim_end().ends_with("exit"));
}

/// The rule for a symmetric B3DL matrix holds for every direction, and the axes cases say
/// which of them are symmetric as their labels claim.
#[test]
fn symmetric_orientation_rule() {
    let mut dirs = vec![
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ];
    for i in 0..200 {
        let t = f64::from(i) * 0.37;
        dirs.push([
            t.sin() * (1.3 * t).cos(),
            (0.7 * t).cos(),
            (2.1 * t).sin() + 0.01,
        ]);
    }
    for d in dirs {
        let v = models::symmetric_orientation(d);
        assert!(models::b3dl_symmetric(d, v), "{d:?} -> {v:?}");
    }
    let v = models::symmetric_orientation([0.0, 0.0, 1.0]);
    assert!((v[0] - 1.0).abs() < 1e-15 && v[1].abs() < 1e-15 && v[2].abs() < 1e-15);
    let v = models::symmetric_orientation([0.0, 1.0, 0.0]);
    assert!(v[0].abs() < 1e-15 && v[1].abs() < 1e-15 && (v[2] + 1.0).abs() < 1e-15);
    let v = models::symmetric_orientation([1.0, 2.0, 2.0]);
    assert!(
        (v[0] - 2.0 / 3.0).abs() < 1e-15
            && (v[1] - 1.0 / 3.0).abs() < 1e-15
            && (v[2] + 2.0 / 3.0).abs() < 1e-15
    );
    for c in models::AXIS_CASES.iter() {
        let sym = models::b3dl_symmetric(c.dir.map(f64::from), c.v.map(f64::from));
        assert_eq!(sym, c.label.contains("(symmetric)"), "{}", c.label);
    }
}

#[test]
fn axes_expected_values() {
    // +X with Fz: 0.960 mm up, rotation about -Y; +Y with Fz: rotation about +X.
    let (u, r) = models::axis_expected(&models::AXIS_CASES[0]);
    assert!((u[2] - 0.96).abs() < 1e-12 && (r[1] + 4.8e-4).abs() < 1e-15);
    let (u, r) = models::axis_expected(&models::AXIS_CASES[3]);
    assert!((u[2] - 0.96).abs() < 1e-12 && (r[0] - 4.8e-4).abs() < 1e-15);
    // +Z with Fz is axial: L/(E*A).
    let (u, _) = models::axis_expected(&models::AXIS_CASES[5]);
    assert!((u[2] - 3000.0 / (30_000.0 * 150_000.0) * 10_000.0).abs() < 1e-15);
    // Axial shortening does not depend on the orientation vector, and the work of the
    // load is positive.
    for c in models::AXIS_CASES.iter() {
        let (u, _) = models::axis_expected(c);
        let d = c.dir.map(f64::from);
        let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let f = c.force.map(f64::from);
        let along: f64 = (0..3).map(|k| u[k] * d[k] / n).sum();
        let fx: f64 = (0..3).map(|k| f[k] * d[k] / n).sum();
        let axial = fx * 10_000.0 * 3000.0 / (30_000.0 * 150_000.0);
        assert!((along - axial).abs() < 1e-12, "{}", c.label);
        assert!(
            (0..3).map(|k| u[k] * f[k]).sum::<f64>() > 0.0,
            "{}",
            c.label
        );
    }
}

#[test]
fn frame_yz_models() {
    let sym = models::frame_yz([0, 0, -1]);
    assert!(sym.contains("orientation B3DL 1 0 0 -1"));
    assert!(sym.contains("cload 1 0 20000 U2 5"));
    assert!(sym.contains("plainrecorder 2 Node RF 1 6\nplainrecorder 3 Element S 1 5 9\n"));
    assert!(sym.contains("element B31 9 5 11 1 1\n"));
    assert!(sym.trim_end().ends_with("exit"));
    assert!(models::frame_yz([0, 0, 1]).contains("orientation B3DL 1 0 0 1"));
}

#[test]
fn axes_work_folders_are_unique() {
    let names: Vec<String> = models::AXIS_CASES.iter().map(models::axis_name).collect();
    assert_eq!(names[0], "axes-pXv001sFz");
    assert_eq!(names[8], "axes-122v21m2sFz");
    let mut sorted = names.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len(), "{names:?}");
}

/// Recorder number, type and the tags of every recorder of a model.
fn recorded(text: &str) -> std::collections::BTreeMap<(String, u32), String> {
    let mut out = std::collections::BTreeMap::new();
    for l in text.lines().filter(|l| l.starts_with("plainrecorder ")) {
        let w: Vec<&str> = l.split_whitespace().collect();
        for t in &w[4..] {
            out.insert((w[3].to_string(), t.parse().unwrap()), w[1].to_string());
        }
    }
    out
}

/// The answers of the house belong to its model: every number has its recorder, every pile is
/// there, and together the piles carry the loads.
#[test]
fn house_answers_fit_the_house() {
    let answers = models::house_answers();
    let count = |k: &str| answers.iter().filter(|a| a.kind == k).count();
    assert_eq!(
        ["U", "S", "BEAMS", "M", "F"].map(count),
        [13, 57, 26, 52, 6]
    );
    let rec = recorded(models::HOUSE);
    for a in &answers {
        let kind = if a.kind == "M" { "S" } else { a.kind.as_str() };
        if kind == "F" {
            continue;
        }
        let number = match kind {
            "U" => "1",
            "S" => "2",
            _ => "3",
        };
        assert_eq!(
            rec.get(&(kind.to_string(), a.tag)).map(String::as_str),
            Some(number),
            "{a:?}"
        );
    }
    let load: f64 = models::HOUSE
        .lines()
        .filter(|l| l.starts_with("cload ") && l.contains(" U3 "))
        .map(|l| l.split_whitespace().nth(3).unwrap().parse::<f64>().unwrap())
        .sum();
    for pick in [
        |a: &models::Answer| a.formulas,
        |a: &models::Answer| a.separate,
        |a: &models::Answer| a.b31,
    ] {
        let piles: f64 = answers.iter().filter(|a| a.kind == "S").map(pick).sum();
        assert!(close(piles, load, 1e-6), "{piles} against {load}");
    }
    let slab = format!(" {}", models::HOUSE_SLAB);
    for l in models::HOUSE
        .lines()
        .filter(|l| l.starts_with("element S4 "))
    {
        assert!(l.ends_with(&slab), "{l}");
    }
}

/// The house with B31 keeps every bar, its section and its axes; in the frequency step the loads
/// become masses.
#[test]
fn house_variants() {
    let count = |t: &str, what: &str| t.lines().filter(|l| l.starts_with(what)).count();
    let b31 = models::house_b31();
    assert_eq!(count(&b31, "element EB31OS "), 0);
    assert_eq!(
        count(&b31, "element B31 "),
        count(models::HOUSE, "element B31 ") + count(models::HOUSE, "element EB31OS ")
    );
    assert!(!b31.contains("B3DOSL") && !b31.contains("BEAMS"));
    // columns 300 x 300, beams of two heights and the grade beams
    for l in b31
        .lines()
        .filter(|l| l.starts_with("section Rectangle3D 1"))
    {
        let w: Vec<&str> = l.split_whitespace().collect();
        for side in &w[3..5] {
            let mm: f64 = side.parse().unwrap();
            assert!((200.0..=800.0).contains(&mm) && mm % 10.0 == 0.0, "{l}");
        }
    }
    let modal = models::house_modal();
    assert_eq!(count(&modal, "cload "), 0);
    assert_eq!(count(&modal, "plainrecorder "), 0);
    let masses: f64 = modal
        .lines()
        .filter(|l| l.starts_with("mass 1"))
        .map(|l| l.split_whitespace().nth(3).unwrap().parse::<f64>().unwrap())
        .sum();
    let piles: f64 = models::house_answers()
        .iter()
        .filter(|a| a.kind == "S")
        .map(|a| -a.formulas)
        .sum();
    assert!(close(masses * 9810.0, piles, 1e-6), "{masses} t");
    assert!(modal.trim_end().ends_with("exit"));
}

/// The grid keeps its balance: the main beam and the cross beam carry P, and without torsion of the
/// main beam the end of the cross beam turns freely.
#[test]
fn grid_answers() {
    use hand::grid::{joint, torsion, A, B, P};
    let ei = hand::E * hand::I_B;
    let (w, turn) = joint(1.0);
    let main = 24.0 * ei / A.powi(3) * w;
    let cross = 12.0 * ei / B.powi(3) * w - 6.0 * ei / B.powi(2) * turn;
    assert!(close(main + cross, P, 1e-12));
    // the moment at the end of the cross beam is the torsion of both halves
    let end = 6.0 * ei / B.powi(2) * w - 4.0 * ei / B * turn;
    assert!(close(end, 2.0 * torsion(1.0), 1e-12));
    let (_, free) = joint(0.0);
    assert!(close(
        4.0 * ei / B * free,
        6.0 * ei / B.powi(2) * joint(0.0).0,
        1e-12
    ));
    let t = models::grid(8, true);
    assert_eq!(t.matches("element EB31OS ").count(), 24);
    assert!(t.contains("fix 1 E 1 17 25\n") && t.contains("cload 1 0 -100000 U3 9\n"));
    assert!(t.contains("plainrecorder 2 Element BEAMS 8 9 17\n"));
    assert_eq!(models::grid(8, false).matches("element B31 ").count(), 24);
}

/// A plate bent evenly by m has the stresses 12*m*z/t^3: the moment comes back.
#[test]
fn moment_of_a_plate_from_its_stresses() {
    let (t, m) = (140.0, [5000.0, -3000.0, 700.0]);
    let z = 0.6f64.sqrt() * t / 2.0;
    let mut row = Vec::new();
    for _ in 0..4 {
        for e in [-z, 0.0, z] {
            // An even stress of the plane does not count, nor does s33, which is zero.
            let s = |k: usize| 12.0 * m[k] * e / (t * t * t) + 0.3 * (k as f64 + 1.0);
            row.extend([s(0), s(1), 0.0, s(2)]);
        }
    }
    let got = models::s4_moment(&row, t).unwrap();
    for k in 0..3 {
        assert!(close(got[k], m[k], 1e-12), "{got:?}");
    }
    assert!(models::s4_moment(&row[..47], t).is_none());
}

/// The first element of the item 9 cantilevers balances the tip loads at both its ends.
#[test]
fn cantilevers_with_a_torque() {
    for c in models::AXIS_CASES.iter() {
        if !models::b3dl_symmetric(c.dir.map(f64::from), c.v.map(f64::from)) {
            continue;
        }
        let t = models::os_axis_case(c);
        assert_eq!(t.matches("element EB31OS ").count(), 4, "{}", c.label);
        assert!(t.contains("plainrecorder 2 Element BEAMS 1\n"));
        let (_, _, row) = models::os_axis_expected(c);
        for (near, far) in [(1, 2), (3, 4)] {
            assert!(
                (row[far] + 0.75 * row[near]).abs() < 1e-6 * models::OS_TORQUE,
                "{}: {row:?}",
                c.label
            );
        }
        assert_eq!(row[5], -row[6]);
    }
}
