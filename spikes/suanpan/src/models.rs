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

/// One member direction of the axes table: a cantilever of section B (local z width 500,
/// local y height 300), L = 3000 mm in four B31, fixed at node 1, 10 kN on the tip node 5.
#[derive(Clone, Copy, Debug)]
pub struct AxisCase {
    pub label: &'static str,
    /// Unit vector of the member, node 1 to node 5.
    pub dir: [i32; 3],
    /// The `orientation B3DL` vector.
    pub v: [i32; 3],
    /// Loaded degree of freedom of the tip and the displacement component read.
    pub dof: &'static str,
    pub component: usize,
    /// `true`: axial load (L/(E*A)); `false`: bending about local y (L^3/(3*E*I_y), I_y = 3.125e9).
    pub axial: bool,
}

/// Members along X, Y and Z with orientation vectors that make the B3DL direction matrix
/// symmetric (X with 0 0 1, Z with 1 0 0) and not symmetric (Y with 0 0 1, Z with 0 1 0).
pub const AXIS_CASES: [AxisCase; 6] = [
    AxisCase {
        label: "+X, v = 0 0 1, Fz",
        dir: [1, 0, 0],
        v: [0, 0, 1],
        dof: "U3",
        component: 2,
        axial: false,
    },
    AxisCase {
        label: "+Y, v = 0 0 1, Fz",
        dir: [0, 1, 0],
        v: [0, 0, 1],
        dof: "U3",
        component: 2,
        axial: false,
    },
    AxisCase {
        label: "+Z, v = 1 0 0, Fx",
        dir: [0, 0, 1],
        v: [1, 0, 0],
        dof: "U1",
        component: 0,
        axial: false,
    },
    AxisCase {
        label: "+Z, v = 1 0 0, Fz",
        dir: [0, 0, 1],
        v: [1, 0, 0],
        dof: "U3",
        component: 2,
        axial: true,
    },
    AxisCase {
        label: "+Z, v = 0 1 0, Fy",
        dir: [0, 0, 1],
        v: [0, 1, 0],
        dof: "U2",
        component: 1,
        axial: false,
    },
    AxisCase {
        label: "+Z, v = 0 1 0, Fz",
        dir: [0, 0, 1],
        v: [0, 1, 0],
        dof: "U3",
        component: 2,
        axial: true,
    },
];

pub fn axis_case(c: &AxisCase) -> String {
    let mut t = format!(
        "# axes table: cantilever {}\n\
         material Elastic1D 1 30000\n\
         section Rectangle3D 1 500 300 1\n\
         orientation B3DL 1 {} {} {}\n",
        c.label, c.v[0], c.v[1], c.v[2]
    );
    for i in 0..5 {
        let d = 750 * i;
        t.push_str(&format!(
            "node {} {} {} {}\n",
            i + 1,
            c.dir[0] * d,
            c.dir[1] * d,
            c.dir[2] * d
        ));
    }
    for i in 0..4 {
        t.push_str(&format!("element B31 {} {} {} 1 1\n", i + 1, i + 1, i + 2));
    }
    t.push_str(&format!(
        "fix 1 E 1\ncload 1 0 10000 {} 5\nplainrecorder 1 Node U 5\n",
        c.dof
    ));
    t.push_str(STATIC);
    t.push_str("analyze ignore-warning\nsave recorder 1\nexit\n");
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
