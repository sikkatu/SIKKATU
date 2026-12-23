// SPDX-License-Identifier: AGPL-3.0-or-later
//! The models: the committed `models/*.sp` and the small ones the probe writes itself (load
//! direction cases for the sign table, Spring01/Spring02 attempts).

pub const REF01: &str = include_str!("../models/ref-01.sp");
pub const REF02: &str = include_str!("../models/ref-02.sp");
pub const REF02_N4: &str = include_str!("../models/ref-02-n4.sp");
pub const REF02_CONS: &str = include_str!("../models/ref-02-cons.sp");
pub const REF05: &str = include_str!("../models/ref-05.sp");
pub const REF06: &str = include_str!("../models/ref-06.sp");
pub const SPRINGS_JOINT: &str = include_str!("../models/springs-joint.sp");
pub const REF09: &str = include_str!("../models/ref-09.sp");
pub const REF09_STIFF: &str = include_str!("../models/ref-09-stiff.sp");
pub const REF09_STIFF_MODAL: &str = include_str!("../models/ref-09-stiff-modal.sp");
pub const RAFT: &str = include_str!("../models/raft-column.sp");
pub const REF11: &str = include_str!("../models/ref-11.sp");
pub const REF12: &str = include_str!("../models/ref-12.sp");
pub const REF12_TRUSS: &str = include_str!("../models/ref-12-truss.sp");
pub const REF12_SINGLE: &str = include_str!("../models/ref-12-single.sp");

const STATIC: &str = "step static 1 1
set ini_step_size 1
set fixed_step_size true
set linear_system
converger RelIncreDisp 1 1E-10 10 0
";

/// One load at the tip of the sign-table cantilever.
#[derive(Clone, Copy, Debug)]
pub struct TipLoad {
    pub label: &'static str,
    pub dof: &'static str,
    /// Positive magnitude; the case is run with + and -.
    pub magnitude: f64,
}

/// Forces 10 kN, moments 1 kN*m (torque) and 10 kN*m.
pub const TIP_LOADS: [TipLoad; 6] = [
    TipLoad {
        label: "Fx",
        dof: "U1",
        magnitude: 10_000.0,
    },
    TipLoad {
        label: "Fy",
        dof: "U2",
        magnitude: 10_000.0,
    },
    TipLoad {
        label: "Fz",
        dof: "U3",
        magnitude: 10_000.0,
    },
    TipLoad {
        label: "Mx",
        dof: "UR1",
        magnitude: 1_000_000.0,
    },
    TipLoad {
        label: "My",
        dof: "UR2",
        magnitude: 10_000_000.0,
    },
    TipLoad {
        label: "Mz",
        dof: "UR3",
        magnitude: 10_000_000.0,
    },
];

/// Length of the sign-table cantilever and of its four elements.
pub const SIGN_L: f64 = 3000.0;
pub const SIGN_LE: f64 = 750.0;

/// The 3D cantilever of the sign table: along +X, section B with local z = global Z,
/// fixed at node 1, load `sign * magnitude` on `dof` of the tip node 5.
pub fn sign_case(load: &TipLoad, sign: f64) -> String {
    let mut t = String::from(
        "# sign table: 3D cantilever along +X, L = 3000 mm, section B, local z = global Z\n\
         material Elastic1D 1 30000\n\
         section Rectangle3D 1 500 300 1\n\
         orientation B3DL 1 0 0 1\n",
    );
    for i in 0..5 {
        t.push_str(&format!("node {} {} 0 0\n", i + 1, 750 * i));
    }
    for i in 0..4 {
        t.push_str(&format!("element B31 {} {} {} 1 1\n", i + 1, i + 1, i + 2));
    }
    t.push_str("fix 1 E 1\n");
    t.push_str(&format!(
        "cload 1 0 {} {} 5\n",
        sign * load.magnitude,
        load.dof
    ));
    t.push_str(
        "plainrecorder 1 Node U 5\nplainrecorder 2 Node RF 1\nplainrecorder 3 Element S 1 4\n",
    );
    t.push_str(STATIC);
    t.push_str("analyze ignore-warning\nsave recorder 1 2 3\nexit\n");
    t
}

/// A Spring01/Spring02 along X between a fixed node 1 and node 2 (1000 mm apart), 1000 N on
/// node 2 along `dir` (X, Y or Z). For X and Z node 2 is held along Y, so only the direction
/// under test can be unstable.
pub fn spring_case(kind: &str, dir: char) -> String {
    let dof = match dir {
        'X' => "U1",
        'Y' => "U2",
        _ => "U3",
    };
    let mut t = format!(
        "# {kind} in a 3D model, 1000 N along {dir}\n\
         material Elastic1D 1 1000\n\
         node 1 0 0 0\n\
         node 2 1000 0 0\n\
         element {kind} 1 1 2 1\n\
         fix 1 U1 1\n\
         fix 2 U2 1\n"
    );
    if dir != 'Y' {
        t.push_str("fix 3 U2 2\n");
    }
    t.push_str(&format!(
        "cload 1 0 1000 {dof} 2\nplainrecorder 1 Node U 2\n"
    ));
    t.push_str(STATIC);
    t.push_str("analyze ignore-warning\nsave recorder 1\nexit\n");
    t
}

/// One member of the axes table: a cantilever of section B (width 500 along local z, height
/// 300 along local y), L = 3000 mm in four B31, fixed at node 1, 10 kN on the tip node 5.
#[derive(Clone, Copy, Debug)]
pub struct AxisCase {
    pub label: &'static str,
    /// Direction of the member, node 1 to node 5, in whole numbers (scaled to L).
    pub dir: [i32; 3],
    /// The `orientation B3DL` vector.
    pub v: [i32; 3],
    /// Global direction of the tip force (a unit axis).
    pub force: [i32; 3],
}

/// Members along X, Y, Z and inclined, each with an orientation vector that keeps the B3DL
/// direction matrix symmetric and with one that does not.
pub const AXIS_CASES: [AxisCase; 10] = [
    AxisCase {
        label: "+X, v = 0 0 1 (symmetric), Fz",
        dir: [1, 0, 0],
        v: [0, 0, 1],
        force: [0, 0, 1],
    },
    AxisCase {
        label: "+X, v = 0 1 0 (not symmetric), Fz",
        dir: [1, 0, 0],
        v: [0, 1, 0],
        force: [0, 0, 1],
    },
    AxisCase {
        label: "+Y, v = 0 0 -1 (symmetric), Fz",
        dir: [0, 1, 0],
        v: [0, 0, -1],
        force: [0, 0, 1],
    },
    AxisCase {
        label: "+Y, v = 0 0 1 (not symmetric), Fz",
        dir: [0, 1, 0],
        v: [0, 0, 1],
        force: [0, 0, 1],
    },
    AxisCase {
        label: "+Z, v = 1 0 0 (symmetric), Fx",
        dir: [0, 0, 1],
        v: [1, 0, 0],
        force: [1, 0, 0],
    },
    AxisCase {
        label: "+Z, v = 1 0 0 (symmetric), Fz",
        dir: [0, 0, 1],
        v: [1, 0, 0],
        force: [0, 0, 1],
    },
    AxisCase {
        label: "+Z, v = 0 1 0 (not symmetric), Fy",
        dir: [0, 0, 1],
        v: [0, 1, 0],
        force: [0, 1, 0],
    },
    AxisCase {
        label: "+Z, v = 0 1 0 (not symmetric), Fz",
        dir: [0, 0, 1],
        v: [0, 1, 0],
        force: [0, 0, 1],
    },
    AxisCase {
        label: "1 2 2, v = 2 1 -2 (symmetric), Fz",
        dir: [1, 2, 2],
        v: [2, 1, -2],
        force: [0, 0, 1],
    },
    AxisCase {
        label: "1 2 2, v = 0 0 1 (not symmetric), Fz",
        dir: [1, 2, 2],
        v: [0, 0, 1],
        force: [0, 0, 1],
    },
];

fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    [a[0] / n, a[1] / n, a[2] / n]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn f3(a: [i32; 3]) -> [f64; 3] {
    a.map(f64::from)
}

/// Local axes as B3DL defines them: x along the member, y = normalise(v x x), z = x x y.
pub fn local_axes(dir: [f64; 3], v: [f64; 3]) -> [[f64; 3]; 3] {
    let x = unit(dir);
    let y = unit(cross(v, x));
    let z = cross(x, y);
    [x, y, z]
}

/// The orientation vector that makes the B3DL direction matrix symmetric for a member along
/// `dir`: the matrix is then the half turn about n = (x + e1)/|x + e1|, and v is its local z,
/// 2*n*n_z - e3. A member along -X takes 0 0 1.
pub fn symmetric_orientation(dir: [f64; 3]) -> [f64; 3] {
    let x = unit(dir);
    let s = [x[0] + 1.0, x[1], x[2]];
    if dot(s, s) < 1e-24 {
        return [0.0, 0.0, 1.0];
    }
    let n = unit(s);
    [
        2.0 * n[0] * n[2],
        2.0 * n[1] * n[2],
        2.0 * n[2] * n[2] - 1.0,
    ]
}

/// Whether the B3DL direction matrix (columns x, y, z) of a member is symmetric.
pub fn b3dl_symmetric(dir: [f64; 3], v: [f64; 3]) -> bool {
    let m = local_axes(dir, v);
    [(0, 1), (0, 2), (1, 2)]
        .iter()
        .all(|&(i, j)| (m[j][i] - m[i][j]).abs() < 1e-12)
}

/// Section B of the axes table: I about local y (bending towards local z) and about local z.
const AX_I_Y: f64 = 300.0 * 500.0 * 500.0 * 500.0 / 12.0;
const AX_I_Z: f64 = 500.0 * 300.0 * 300.0 * 300.0 / 12.0;
const AX_A: f64 = 300.0 * 500.0;
const AX_E: f64 = 30_000.0;
/// Length of the axes cantilevers, mm.
pub const AX_L: f64 = 3000.0;
const AX_P: f64 = 10_000.0;

/// Tip displacement and rotation of the cantilever by beam theory in the member's true local
/// axes (global components).
pub fn axis_expected(c: &AxisCase) -> ([f64; 3], [f64; 3]) {
    let [x, y, z] = local_axes(f3(c.dir), f3(c.v));
    let f = f3(c.force).map(|k| k * AX_P);
    let mut u = [0.0; 3];
    let mut r = [0.0; 3];
    let fa = dot(f, x);
    for k in 0..3 {
        u[k] += fa * AX_L / (AX_E * AX_A) * x[k];
    }
    for (e, i) in [(y, AX_I_Z), (z, AX_I_Y)] {
        let ft = dot(f, e);
        let rot = cross(x, e);
        for k in 0..3 {
            u[k] += ft * AX_L.powi(3) / (3.0 * AX_E * i) * e[k];
            r[k] += ft * AX_L.powi(2) / (2.0 * AX_E * i) * rot[k];
        }
    }
    (u, r)
}

/// Name of the work folder of an axes case: `+X, v = 0 0 1 (symmetric), Fz` -> `axes-pXv001sFz`.
pub fn axis_name(c: &AxisCase) -> String {
    let short = c
        .label
        .replace("(not symmetric)", "n")
        .replace("(symmetric)", "s")
        .replace([' ', ',', '='], "")
        .replace('+', "p")
        .replace('-', "m");
    format!("axes-{short}")
}

pub fn axis_case(c: &AxisCase) -> String {
    let dir = f3(c.dir);
    let norm = dot(dir, dir).sqrt();
    let mut t = format!(
        "# axes table: cantilever {}\n\
         material Elastic1D 1 30000\n\
         section Rectangle3D 1 500 300 1\n\
         orientation B3DL 1 {} {} {}\n",
        c.label, c.v[0], c.v[1], c.v[2]
    );
    for i in 0..5 {
        // whole millimetres when |dir| is whole (1 2 2 has length 3)
        let s = 750.0 * f64::from(i) / norm;
        t.push_str(&format!(
            "node {} {} {} {}\n",
            i + 1,
            dir[0] * s,
            dir[1] * s,
            dir[2] * s
        ));
    }
    for i in 0..4 {
        t.push_str(&format!("element B31 {} {} {} 1 1\n", i + 1, i + 1, i + 2));
    }
    t.push_str("fix 1 E 1\n");
    for (k, dof) in ["U1", "U2", "U3"].iter().enumerate() {
        if c.force[k] != 0 {
            t.push_str(&format!(
                "cload 1 0 {} {dof} 5\n",
                AX_P * f64::from(c.force[k])
            ));
        }
    }
    t.push_str("plainrecorder 1 Node U 5\n");
    t.push_str(STATIC);
    t.push_str("analyze ignore-warning\nsave recorder 1\nexit\n");
    t
}

/// ref-05 turned into the YZ plane: the beam runs along Y with orientation `v`, the columns
/// along Z with 1 0 0; P = 20 kN along +Y at the top of the column at y = 0. The answers are
/// those of ref-05 whatever the plane, if the element axes are right. Element 9 is the first
/// beam element (from the loaded column), recorded for its axial force.
pub fn frame_yz(v: [i32; 3]) -> String {
    let mut t = format!(
        "# ref-05 in the YZ plane, beam orientation {} {} {}\n\
         material Elastic1D 1 30000\n\
         section Rectangle3D 1 500 300 1\n\
         section Rectangle3D 2 400 400 1\n\
         orientation B3DL 1 {} {} {}\n\
         orientation B3DL 2 1 0 0\n",
        v[0], v[1], v[2], v[0], v[1], v[2]
    );
    for i in 0..5 {
        t.push_str(&format!("node {} 0 0 {}\n", 1 + i, 750 * i));
    }
    for i in 0..5 {
        t.push_str(&format!("node {} 0 6000 {}\n", 6 + i, 750 * i));
    }
    for i in 0..3 {
        t.push_str(&format!("node {} 0 {} 3000\n", 11 + i, 1500 * (i + 1)));
    }
    let mut e = 1;
    for i in 0..4 {
        t.push_str(&format!("element B31 {e} {} {} 2 2\n", 1 + i, 2 + i));
        e += 1;
    }
    for i in 0..4 {
        t.push_str(&format!("element B31 {e} {} {} 2 2\n", 6 + i, 7 + i));
        e += 1;
    }
    let chain = [5, 11, 12, 13, 10];
    for w in chain.windows(2) {
        t.push_str(&format!("element B31 {e} {} {} 1 1\n", w[0], w[1]));
        e += 1;
    }
    let rest = "2 3 4 5 7 8 9 10 11 12 13";
    t.push_str(&format!(
        "fix 1 E 1 6\nfix 2 U1 {rest}\nfix 3 UR2 {rest}\nfix 4 UR3 {rest}\n"
    ));
    t.push_str("cload 1 0 20000 U2 5\n");
    t.push_str(
        "plainrecorder 1 Node U 5\nplainrecorder 2 Node RF 1 6\nplainrecorder 3 Element S 1 5 9\n",
    );
    t.push_str(STATIC);
    t.push_str("analyze ignore-warning\nsave recorder 1 2 3\nexit\n");
    t
}

/// Removes the recorders a build does not have (4.3 has neither `Modal` nor `ModalForce`;
/// an unknown recorder is an error there, and `analyze` then refuses to run).
pub fn without_modal_recorders(model: &str) -> String {
    model
        .lines()
        .filter(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            !(w.first() == Some(&"hdf5recorder")
                && matches!(w.get(2), Some(&"Modal") | Some(&"ModalForce")))
        })
        .map(|l| format!("{l}\n"))
        .collect()
}

// Item 9: EB31OS, the elastic beam with true torsion.

/// A whole house (models/house.sp) and its answers.
pub const HOUSE: &str = include_str!("../models/house.sp");
pub const HOUSE_EXPECTED: &str = include_str!("../models/house.expected.tsv");

/// Torque about the member at the tip of the EB31OS cantilevers, N*mm.
pub const OS_TORQUE: f64 = 1_000_000.0;

/// The properties of an EB31OS of section B: E, G, A, IZ (deflection along local y), IY (along
/// local z), J and no warping constant. In the axes cases the 500 mm side lies along local z.
fn os_section(iz: f64, iy: f64) -> String {
    format!(
        "{} {} {} {iz} {iy} {} 0",
        AX_E,
        crate::hand::grid::G,
        AX_A,
        crate::hand::torsion_constant(300.0, 500.0)
    )
}

/// A cantilever of the axes table made of EB31OS: the same tip force and a torque about the member.
pub fn os_axis_case(c: &AxisCase) -> String {
    let dir = f3(c.dir);
    let norm = dot(dir, dir).sqrt();
    let mut t = format!(
        "# item 9: EB31OS cantilever {}, and a torque of 1 kN*m about it\n\
         orientation B3DOSL 1 {} {} {}\n",
        c.label, c.v[0], c.v[1], c.v[2]
    );
    for i in 0..5 {
        let s = 750.0 * f64::from(i) / norm;
        t.push_str(&format!(
            "node {} {} {} {}\n",
            i + 1,
            dir[0] * s,
            dir[1] * s,
            dir[2] * s
        ));
    }
    let section = os_section(AX_I_Z, AX_I_Y);
    for i in 0..4 {
        t.push_str(&format!(
            "element EB31OS {} {} {} {section} 1\n",
            i + 1,
            i + 1,
            i + 2
        ));
    }
    // E holds the six usual freedoms; the seventh, warping, stays free, so the twist is T*L/(G*J)
    t.push_str("fix 1 E 1\n");
    let mut load = 0;
    for (k, dof) in ["U1", "U2", "U3"].iter().enumerate() {
        if c.force[k] != 0 {
            load += 1;
            t.push_str(&format!(
                "cload {load} 0 {} {dof} 5\n",
                AX_P * f64::from(c.force[k])
            ));
        }
    }
    for (k, dof) in ["UR1", "UR2", "UR3"].iter().enumerate() {
        if c.dir[k] != 0 {
            load += 1;
            t.push_str(&format!(
                "cload {load} 0 {} {dof} 5\n",
                OS_TORQUE * dir[k] / norm
            ));
        }
    }
    t.push_str("plainrecorder 1 Node U 5\nplainrecorder 2 Element BEAMS 1\n");
    t.push_str(STATIC);
    t.push_str("analyze ignore-warning\nsave recorder 1 2\nexit\n");
    t
}

/// The answers of `os_axis_case`: the tip displacement, the tip rotation with the twist, and the
/// row of `BEAMS` of the first element: N, Mz and My at both ends, torsion at both ends. The
/// numbers of the first end act on the element from the support, those of the second from beyond.
pub fn os_axis_expected(c: &AxisCase) -> ([f64; 3], [f64; 3], [f64; 7]) {
    let (u, mut r) = axis_expected(c);
    let [x, y, z] = local_axes(f3(c.dir), f3(c.v));
    let twist =
        OS_TORQUE * AX_L / (crate::hand::grid::G * crate::hand::torsion_constant(300.0, 500.0));
    for k in 0..3 {
        r[k] += twist * x[k];
    }
    let f = f3(c.force).map(|k| k * AX_P);
    let (n, vy, vz) = (dot(f, x), dot(f, y), dot(f, z));
    let far = AX_L - 750.0;
    let row = [
        n,
        -vy * AX_L,
        vy * far,
        vz * AX_L,
        -vz * far,
        -OS_TORQUE,
        OS_TORQUE,
    ];
    (u, r, row)
}

/// The grid of `hand::grid`: each half of the main beam and the cross beam in `n` elements,
/// EB31OS or B31. Nodes 1..=2n+1 along the main beam, the middle one is n+1; then the cross beam.
pub fn grid(n: u32, true_torsion: bool) -> String {
    use crate::hand::grid::{A, B, P};
    let mut t = String::from("# item 9: a cross beam on a main beam that twists\n");
    if true_torsion {
        t.push_str("orientation B3DOSL 1 0 0 1\norientation B3DOSL 2 0 0 -1\n");
    } else {
        t.push_str(
            "material Elastic1D 1 30000\nsection Rectangle3D 1 500 300 1\n\
             orientation B3DL 1 0 0 1\norientation B3DL 2 0 0 -1\n",
        );
    }
    let (da, db) = (A / f64::from(n), B / f64::from(n));
    for i in 0..=2 * n {
        t.push_str(&format!("node {} {} 0 0\n", i + 1, da * f64::from(i) - A));
    }
    for i in 1..=n {
        t.push_str(&format!(
            "node {} 0 {} 0\n",
            2 * n + 1 + i,
            db * f64::from(i)
        ));
    }
    let section = os_section(AX_I_Z, AX_I_Y);
    let mut line = |e: u32, i: u32, j: u32, o: u32| {
        t.push_str(&if true_torsion {
            format!("element EB31OS {e} {i} {j} {section} {o}\n")
        } else {
            format!("element B31 {e} {i} {j} 1 {o}\n")
        });
    };
    for i in 1..=2 * n {
        line(i, i, i + 1, 1);
    }
    for i in 1..=n {
        let from = if i == 1 { n + 1 } else { 2 * n + i };
        line(2 * n + i, from, 2 * n + 1 + i, 2);
    }
    t.push_str(&format!("fix 1 E 1 {} {}\n", 2 * n + 1, 3 * n + 1));
    t.push_str(&format!("cload 1 0 {} U3 {}\n", -P, n + 1));
    t.push_str(&format!("plainrecorder 1 Node U {}\n", n + 1));
    let (kind, list) = if true_torsion {
        ("BEAMS", format!("{n} {} {}", n + 1, 2 * n + 1))
    } else {
        ("S", format!("{}", 2 * n + 1))
    };
    t.push_str(&format!("plainrecorder 2 Element {kind} {list}\n"));
    t.push_str(STATIC);
    t.push_str("analyze ignore-warning\nsave recorder 1 2\nexit\n");
    t
}

/// One line of `house.expected.tsv`.
#[derive(Clone, Debug)]
pub struct Answer {
    /// U, S, BEAMS, M or F: which recorder the number comes from.
    pub kind: String,
    /// The node, the element or the number of the frequency.
    pub tag: u32,
    /// The place in the recorder row.
    pub at: usize,
    /// By the formulas of suanPan's elements.
    pub formulas: f64,
    /// By a separate calculation.
    pub separate: f64,
    /// By the formulas with B31 in place of EB31OS.
    pub b31: f64,
    pub what: String,
}

pub fn house_answers() -> Vec<Answer> {
    HOUSE_EXPECTED
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let w: Vec<&str> = l.split('\t').collect();
            assert_eq!(w.len(), 7, "house.expected.tsv: {l}");
            let num = |i: usize| w[i].parse::<f64>().unwrap_or_else(|e| panic!("{l}: {e}"));
            Answer {
                kind: w[0].to_string(),
                tag: w[1].parse().unwrap_or_else(|e| panic!("{l}: {e}")),
                at: w[2].parse().unwrap_or_else(|e| panic!("{l}: {e}")),
                formulas: num(3),
                separate: num(4),
                b31: num(5),
                what: w[6].to_string(),
            }
        })
        .collect()
}

/// house.sp with a B31 of the same section in place of every EB31OS.
pub fn house_b31() -> String {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut body = String::new();
    for l in HOUSE.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.first() == Some(&"orientation") && w.get(1) == Some(&"B3DOSL") {
            body.push_str(&l.replace("B3DOSL", "B3DL"));
        } else if w.first() == Some(&"element") && w.get(1) == Some(&"EB31OS") {
            let v: Vec<f64> = w[5..12].iter().map(|x| x.parse().unwrap()).collect();
            // A = b*h; the side along local y is in IZ, the side along local z in IY
            let (along_y, along_z) = (
                (12.0 * v[3] / v[2]).sqrt().round(),
                (12.0 * v[4] / v[2]).sqrt().round(),
            );
            let s = format!("{along_z} {along_y}");
            let k = match sections.iter().position(|(have, _)| *have == s) {
                Some(k) => k,
                None => {
                    let tag = 101 + sections.len();
                    sections.push((s.clone(), format!("section Rectangle3D {tag} {s} 6\n")));
                    sections.len() - 1
                }
            };
            body.push_str(&format!(
                "element B31 {} {} {} {} {}",
                w[2],
                w[3],
                w[4],
                101 + k,
                w[12]
            ));
        } else if l.starts_with("plainrecorder 3 Element BEAMS") {
            body.push_str(&l.replace("BEAMS", "S"));
        } else {
            body.push_str(l);
        }
        body.push('\n');
    }
    let head: String = sections.iter().map(|(_, l)| l.as_str()).collect();
    format!("material Elastic1D 6 30000\n{head}{body}")
}

/// house.sp in a frequency step: the vertical loads of the nodes as masses, six frequencies.
pub fn house_modal() -> String {
    let mut t = String::new();
    for l in HOUSE.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w.first() {
            Some(&"cload") => {
                if w[4] == "U3" {
                    let weight: f64 = -w[3].parse::<f64>().unwrap();
                    let node: u32 = w[5].parse().unwrap();
                    t.push_str(&format!(
                        "mass {} {node} {} 1 2 3\n",
                        10_000 + node,
                        weight / 9810.0
                    ));
                }
            }
            Some(&"plainrecorder") => break,
            _ => {
                t.push_str(l);
                t.push('\n');
            }
        }
    }
    t.push_str(
        "hdf5recorder 1 Eigen\nstep frequency 1 6\nanalyze ignore-warning\npeek eigenvalue\n\
         save recorder 1\nexit\n",
    );
    t
}

/// The bending moments (x, y, twist) of an S4 per unit of width, from its row of `Element S`:
/// stresses at 2 x 2 points in its plane, at each of them in 3 Gauss points through `t`. A
/// point gives four numbers, s11, s22, s33 and s12 (`Elastic2D::record`): the third is zero.
pub fn s4_moment(row: &[f64], t: f64) -> Option<[f64; 3]> {
    let row = row.get(0..48)?;
    let z = (0.6f64).sqrt();
    let mut m = [0.0; 3];
    for p in 0..4 {
        for (k, (xi, w)) in [(-z, 5.0 / 9.0), (0.0, 8.0 / 9.0), (z, 5.0 / 9.0)]
            .into_iter()
            .enumerate()
        {
            for (m, c) in m.iter_mut().zip([0, 1, 3]) {
                *m += row[12 * p + 4 * k + c] * w * xi * t * t / 4.0 / 4.0;
            }
        }
    }
    Some(m)
}

/// Thickness of every slab of the house, mm.
pub const HOUSE_SLAB: f64 = 140.0;
