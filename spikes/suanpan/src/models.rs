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
