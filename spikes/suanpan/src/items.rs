// SPDX-License-Identifier: AGPL-3.0-or-later
//! The spike items: each runs its models and adds checks and tables to the report.

use std::path::{Path, PathBuf};

use crate::h5::{self, Reader};
use crate::models::{self, TipLoad, SIGN_L, TIP_LOADS};
use crate::{
    b31_point, compare_recorders, fmt_num, hand, parse_eigen_log, run_model, Check, Report, Run,
    RunOptions, Suanpan,
};

/// What every item needs.
pub struct Ctx<'a> {
    pub sp: &'a Suanpan,
    pub work: PathBuf,
    pub report: &'a mut Report,
}

impl Ctx<'_> {
    /// Runs a model; writes a line with the exit code and the time, and the first problems of
    /// the log when there are any.
    fn run(&mut self, model: &str, name: &str, opt: &RunOptions) -> Option<Run> {
        match run_model(self.sp, model, name, &self.work, opt) {
            Ok(r) => {
                let code = r
                    .code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "signal".into());
                let problems = r.problems(3);
                let mut line = format!("- `{name}`: exit {code}, {:.2} s", r.seconds);
                if !problems.is_empty() {
                    line.push_str(&format!("; log: `{}`", problems.join(" / ")));
                }
                self.report.line(&line);
                Some(r)
            }
            Err(e) => {
                self.report.line(&format!("- `{name}`: not started: {e}"));
                None
            }
        }
    }

    /// The last row of a recorder file, or a report line saying why there is none.
    fn rec(&mut self, run: &Run, file: &str) -> Option<Vec<f64>> {
        match run.recorder(file) {
            Ok(v) => Some(v),
            Err(e) => {
                self.report.line(&format!("  - missing `{file}`: {e}"));
                None
            }
        }
    }
}

fn get(v: &Option<Vec<f64>>, i: usize) -> Option<f64> {
    v.as_ref().and_then(|v| v.get(i).copied())
}

/// Which of M1 (index 1) and M2 (index 2) carries the moment in these B31 rows.
fn moment_index(rows: &[Option<Vec<f64>>]) -> usize {
    let mut best = [0.0f64; 3];
    for r in rows.iter().flatten() {
        for p in 0..6 {
            if let Some(s) = b31_point(r, p) {
                for k in 1..3 {
                    best[k] = best[k].max(s[k].abs());
                }
            }
        }
    }
    if best[2] >= best[1] {
        2
    } else {
        1
    }
}

/// |moment| at integration point `p` of element row `e` (1-based) in `rows`.
fn moment_at(rows: &[Option<Vec<f64>>], e: usize, p: usize, k: usize) -> Option<f64> {
    let r = rows.get(e - 1)?.as_ref()?;
    b31_point(r, p).map(|s| s[k].abs())
}

/// Item 2: ref-01 and ref-02 (and ref-05) against hand formulas.
pub fn item2(ctx: &mut Ctx) {
    ctx.report
        .line("## 2. ref-01 and ref-02 against hand formulas (plus ref-05)");
    ctx.report.line("");
    let from = ctx.report.checks.len();
    let q = RunOptions::quiet();

    // ref-01
    if let Some(r) = ctx.run(models::REF01, "ref-01", &q) {
        let u = ctx.rec(&r, "R1-U5.txt");
        let rf = ctx.rec(&r, "R2-RF1.txt");
        let rows: Vec<Option<Vec<f64>>> = (1..=4)
            .map(|e| ctx.rec(&r, &format!("R3-S{e}.txt")))
            .collect();
        ctx.report.add(Check::new(
            "2",
            "ref-01 tip deflection, mm (-U3 of node 5)",
            get(&u, 2).map(|v| -v),
            hand::ref01::tip_deflection(),
            0.005,
        ));
        ctx.report.add(Check::new(
            "2",
            "ref-01 reaction, N (RF3 of node 1)",
            get(&rf, 2),
            hand::ref01::P,
            0.005,
        ));
        let k = moment_index(&rows);
        let pl = hand::ref01::P * hand::ref01::L;
        for (x, e, p) in [
            (0.0, 1, 0),
            (750.0, 2, 0),
            (1500.0, 3, 0),
            (2250.0, 4, 0),
            (3000.0, 4, 5),
        ] {
            ctx.report.add(
                Check::new(
                    "2",
                    &format!("ref-01 |M| at x = {x} mm, N*mm (S[{k}])"),
                    moment_at(&rows, e, p, k),
                    hand::ref01::moment(x),
                    0.005,
                )
                .scale(pl),
            );
        }
        for e in 1..=4 {
            let v = match (moment_at(&rows, e, 0, k), moment_at(&rows, e, 5, k)) {
                (Some(a), Some(b)) => Some((a - b).abs() / 750.0),
                _ => None,
            };
            ctx.report.add(
                Check::new(
                    "2",
                    &format!("ref-01 shear from the moment slope, element {e}, N"),
                    v,
                    hand::ref01::P,
                    0.005,
                )
                .note("B31 records no shear"),
            );
        }
    }

    // The command line with -np gives the same recorder files (it only hides the log).
    for (model, tag) in [(models::REF01, "ref-01"), (models::REF02, "ref-02")] {
        let a = ctx.run(model, &format!("{tag}-log"), &q);
        let b = ctx.run(model, &format!("{tag}-np"), &RunOptions::no_print());
        if let (Some(a), Some(b)) = (a, b) {
            let diff = compare_recorders(&a, &b);
            ctx.report.add(
                Check::new(
                    "2",
                    &format!("{tag}: `-nu -nc -np` gives the same recorder files as `-nu -nc`"),
                    Some(if diff.is_none() { 0.0 } else { 1.0 }),
                    0.0,
                    0.0,
                )
                .scale(1.0)
                .note(&diff.unwrap_or_else(|| "identical".into())),
            );
        }
    }

    // ref-02, 16 sub-elements
    if let Some(r) = ctx.run(models::REF02, "ref-02", &q) {
        let u = ctx.rec(&r, "R1-U9.txt");
        let r1 = ctx.rec(&r, "R2-RF1.txt");
        let r17 = ctx.rec(&r, "R2-RF17.txt");
        let rows: Vec<Option<Vec<f64>>> = (1..=16)
            .map(|e| ctx.rec(&r, &format!("R3-S{e}.txt")))
            .collect();
        ctx.report.add(Check::new(
            "2",
            "ref-02 mid-span deflection, mm (-U3 of node 9)",
            get(&u, 2).map(|v| -v),
            hand::ref02::mid_deflection(),
            0.005,
        ));
        // RF is the sum of element forces at the node: reaction + the load applied there
        // (lineudl3d puts q*le/2 = 1875 N down on each end node).
        let end_load = -hand::ref02::Q * 375.0 / 2.0;
        for (node, v) in [(1, &r1), (17, &r17)] {
            ctx.report.add(
                Check::new(
                    "2",
                    &format!("ref-02 reaction at node {node}, N (RF3 minus the load at the node)"),
                    get(v, 2).map(|x| x - end_load),
                    hand::ref02::reaction(),
                    0.005,
                )
                .note(&format!(
                    "RF3 itself {}",
                    get(v, 2).map(fmt_num).unwrap_or_default()
                )),
            );
        }
        let k = moment_index(&rows);
        let mid = hand::ref02::moment(3000.0);
        for (x, e, p) in [
            (0.0, 1, 0),
            (1500.0, 5, 0),
            (3000.0, 9, 0),
            (4500.0, 13, 0),
            (6000.0, 16, 5),
        ] {
            ctx.report.add(
                Check::new(
                    "2",
                    &format!("ref-02 |M| at x = {x} mm, N*mm (S[{k}])"),
                    moment_at(&rows, e, p, k),
                    hand::ref02::moment(x),
                    0.005,
                )
                .scale(mid),
            );
        }
    }

    // ref-02 with four sub-elements: lumped (lineudl3d) and consistent nodal loads
    for (model, name, what) in [
        (models::REF02_N4, "ref-02-n4", "lineudl3d, 4 sub-elements"),
        (
            models::REF02_CONS,
            "ref-02-cons",
            "consistent nodal loads, 4 sub-elements",
        ),
    ] {
        if let Some(r) = ctx.run(model, name, &q) {
            let u = ctx.rec(&r, "R1-U3.txt");
            let rows: Vec<Option<Vec<f64>>> = (1..=4)
                .map(|e| ctx.rec(&r, &format!("R3-S{e}.txt")))
                .collect();
            let k = moment_index(&rows);
            let mut c = Check::new(
                "2",
                &format!("{name} mid-span deflection, mm ({what})"),
                get(&u, 2).map(|v| -v),
                hand::ref02::mid_deflection(),
                0.005,
            )
            .finding();
            if name == "ref-02-n4" {
                c = c.note(&format!(
                    "lumping alone predicts {}",
                    fmt_num(hand::ref02::mid_deflection_lumped(4))
                ));
            }
            ctx.report.add(c);
            ctx.report.add(
                Check::new(
                    "2",
                    &format!("{name} |M| at mid-span, N*mm (S[{k}] of element 2 at node 3)"),
                    moment_at(&rows, 2, 5, k),
                    hand::ref02::moment(3000.0),
                    0.005,
                )
                .finding(),
            );
        }
    }

    // ref-05, portal frame: 2% (the hand solution ignores axial strain)
    if let Some(r) = ctx.run(models::REF05, "ref-05", &q) {
        let u5 = ctx.rec(&r, "R1-U5.txt");
        let rf1 = ctx.rec(&r, "R2-RF1.txt");
        let rf6 = ctx.rec(&r, "R2-RF6.txt");
        let rows: Vec<Option<Vec<f64>>> = [1, 4, 5, 8]
            .iter()
            .map(|e| ctx.rec(&r, &format!("R3-S{e}.txt")))
            .collect();
        ctx.report.add(Check::new(
            "2",
            "ref-05 sway, mm (U1 of node 5)",
            get(&u5, 0),
            hand::ref05::sway(),
            0.02,
        ));
        let k = moment_index(&rows);
        let pick = |i: usize, p: usize| {
            rows[i]
                .as_ref()
                .and_then(|r| b31_point(r, p))
                .map(|s| s[k].abs())
        };
        for (what, v, h) in [
            ("left base", pick(0, 0), hand::ref05::base_moment()),
            ("right base", pick(2, 0), hand::ref05::base_moment()),
            (
                "left column at the beam",
                pick(1, 5),
                hand::ref05::top_moment(),
            ),
            (
                "right column at the beam",
                pick(3, 5),
                hand::ref05::top_moment(),
            ),
        ] {
            ctx.report.add(Check::new(
                "2",
                &format!("ref-05 |M| {what}, N*mm (S[{k}])"),
                v,
                h,
                0.02,
            ));
        }
        for (node, v) in [(1, &rf1), (6, &rf6)] {
            ctx.report.add(Check::new(
                "2",
                &format!("ref-05 |horizontal reaction| at node {node}, N"),
                get(v, 0).map(f64::abs),
                hand::ref05::reaction(),
                0.02,
            ));
        }
    }
    ctx.report.line("");
    ctx.report.table_from(from);
}

/// Statics value of the load effect at the support section x = 0 for a tip load.
fn statics_at_support(load: &TipLoad, sign: f64) -> f64 {
    let m = sign * load.magnitude;
    match load.label {
        "Fx" => m,
        "Fy" | "Fz" => m * SIGN_L,
        _ => m,
    }
}

/// Item 3: which component of `Element S` of a B31 is N, Mz, My; signs; shear and torsion.
pub fn item3(ctx: &mut Ctx) {
    ctx.report
        .line("## 3. B31 `Element S` components, signs and axes (cantilever along +X, local z = global Z)");
    ctx.report.line("");
    ctx.report.line(
        "Each load at the tip node, + and -. `S` at x = 0 (first point of element 1) divided by the statics value \
         at the support (Fx; Fy*L; Fz*L; the moment itself). RF = support force at node 1.",
    );
    ctx.report.line("");
    let q = RunOptions::quiet();
    let mut rows_out: Vec<String> = Vec::new();
    let from = ctx.report.checks.len();
    for load in TIP_LOADS.iter() {
        let mut ratios: [[Option<f64>; 3]; 2] = [[None; 3]; 2];
        let mut tip_twist = None;
        for (si, sign) in [1.0, -1.0].into_iter().enumerate() {
            let name = format!("sign-{}{}", if sign > 0.0 { "+" } else { "-" }, load.label);
            let model = models::sign_case(load, sign);
            let Some(r) = ctx.run(&model, &name, &q) else {
                continue;
            };
            let s1 = ctx.rec(&r, "R3-S1.txt");
            let rf = ctx.rec(&r, "R2-RF1.txt");
            let u = ctx.rec(&r, "R1-U5.txt");
            let statics = statics_at_support(load, sign);
            let at0 = s1.as_ref().and_then(|v| b31_point(v, 0));
            let scale = load.magnitude
                * if load.label.starts_with('F') && load.label != "Fx" {
                    SIGN_L
                } else {
                    1.0
                };
            if let Some(s) = at0 {
                for k in 0..3 {
                    if s[k].abs() > 1e-6 * scale {
                        ratios[si][k] = Some(s[k] / statics);
                    }
                }
            }
            if load.label == "Mx" {
                tip_twist = get(&u, 3);
            }
            rows_out.push(format!(
                "| {}{} | {} | {} | {} |",
                if sign > 0.0 { "+" } else { "-" },
                load.label,
                at0.map(|s| s.map(fmt_num).join(", "))
                    .unwrap_or_else(|| "none".into()),
                rf.as_ref()
                    .map(|v| v.iter().map(|x| fmt_num(*x)).collect::<Vec<_>>().join(", "))
                    .unwrap_or_else(|| "none".into()),
                u.as_ref()
                    .map(|v| v.iter().map(|x| fmt_num(*x)).collect::<Vec<_>>().join(", "))
                    .unwrap_or_else(|| "none".into()),
            ));
        }
        for (k, (ra, rb)) in ratios[0].iter().zip(ratios[1].iter()).enumerate() {
            match (*ra, *rb) {
                (Some(a), Some(b)) => {
                    ctx.report.add(
                        Check::new(
                            "3",
                            &format!("{}: S[{k}] / statics, + load", load.label),
                            Some(a.abs()),
                            1.0,
                            0.005,
                        )
                        .note(&format!("sign {:+}", a.signum())),
                    );
                    ctx.report.add(
                        Check::new(
                            "3",
                            &format!(
                                "{}: S[{k}] flips with the load (ratio + minus ratio -)",
                                load.label
                            ),
                            Some(a - b),
                            0.0,
                            1e-9,
                        )
                        .scale(1.0),
                    );
                }
                (None, None) => {}
                _ => ctx.report.line(&format!(
                    "- {}: S[{k}] is non-zero for one sign only",
                    load.label
                )),
            }
        }
        if load.label == "Mx" {
            let g = hand::E / (2.0 * 1.2);
            let j = hand::torsion_constant(300.0, 500.0);
            let physical = load.magnitude * SIGN_L / (g * j);
            ctx.report.add(
                Check::new(
                    "3",
                    "Mx: tip twist UR1 against T*L/(G*J), G = E/2.4, J of 300 x 500",
                    tip_twist,
                    physical,
                    0.005,
                )
                .finding()
                .note("B31 sets its torsion stiffness to 1e3 times its largest bending/axial term"),
            );
        }
    }
    ctx.report.line("");
    ctx.report.line("| load at the tip | S at x = 0: S[0], S[1], S[2] | RF of node 1 (U1..UR3) | U of node 5 (U1..UR3) |");
    ctx.report.line("| --- | --- | --- | --- |");
    for l in rows_out {
        ctx.report.line(&l);
    }
    ctx.report.line("");
    ctx.report.table_from(from);

    // Axes: members along X, Y, Z; the B3DL vector with a symmetric and a non-symmetric
    // direction matrix (suanPan applies the matrix built from the local axes as columns to
    // global vectors directly; that is right only when the matrix is symmetric).
    ctx.report.line(
        "Axes: cantilevers of section B, 10 kN at the tip, against beam theory in the member's own \
         local axes; relative error of the tip displacement and of the tip rotation (vectors). \
         Symmetric: the B3DL direction matrix is symmetric for that member and vector.",
    );
    ctx.report.line("");
    let from = ctx.report.checks.len();
    // Relative error of a 3-vector. A zero expected vector (no rotation under an axial load) is
    // measured against `floor` instead: the tip displacement over the length.
    let rel = |got: Option<&[f64]>, want: &[f64; 3], floor: f64| -> Option<f64> {
        let got = got?;
        let d: f64 = (0..3)
            .map(|k| (got[k] - want[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        let n: f64 = want.iter().map(|w| w * w).sum::<f64>().sqrt();
        Some(d / n.max(floor))
    };
    for c in models::AXIS_CASES.iter() {
        let name = models::axis_name(c);
        let Some(r) = ctx.run(&models::axis_case(c), &name, &q) else {
            continue;
        };
        let u = ctx.rec(&r, "R1-U5.txt");
        let (want_u, want_r) = models::axis_expected(c);
        let symmetric = models::b3dl_symmetric(c.dir.map(f64::from), c.v.map(f64::from));
        let shown = u
            .as_ref()
            .map(|v| v.iter().map(|x| fmt_num(*x)).collect::<Vec<_>>().join(", "))
            .unwrap_or_else(|| "none".into());
        let want = want_u
            .iter()
            .chain(want_r.iter())
            .map(|x| fmt_num(*x))
            .collect::<Vec<_>>()
            .join(", ");
        let floor = want_u.iter().map(|w| w * w).sum::<f64>().sqrt() / models::AX_L;
        for (what, got, exp) in [
            (
                "displacement",
                rel(u.as_ref().and_then(|v| v.get(0..3)), &want_u, 0.0),
                "u",
            ),
            (
                "rotation",
                rel(u.as_ref().and_then(|v| v.get(3..6)), &want_r, floor),
                "r",
            ),
        ] {
            let mut ch = Check::new(
                "3",
                &format!("axes {}: tip {what}, relative error", c.label),
                got,
                0.0,
                0.005,
            )
            .scale(1.0);
            if exp == "u" {
                ch = ch.note(&format!("suanPan {shown}; theory {want}"));
            }
            if !symmetric {
                ch = ch.finding();
            }
            ctx.report.add(ch);
        }
    }
    // A frame turned into the YZ plane: the same numbers as ref-05 in the XZ plane, to the last
    // digits, only if the beam along Y has a symmetric matrix. Sway and base moments hardly
    // feel a wrong beam matrix (it turns the beam's shear and axial force), so the vertical
    // reactions and the beam's axial force are compared too; by statics the beam carries the
    // horizontal reaction of the unloaded column.
    let xz = ctx.run(models::REF05, "ref-05-xz", &q).map(|r| {
        let u5 = ctx.rec(&r, "R1-U5.txt");
        let rf1 = ctx.rec(&r, "R2-RF1.txt");
        let rf6 = ctx.rec(&r, "R2-RF6.txt");
        let rows: Vec<Option<Vec<f64>>> = [1, 5]
            .iter()
            .map(|e| ctx.rec(&r, &format!("R3-S{e}.txt")))
            .collect();
        let k = moment_index(&rows);
        [
            get(&u5, 0),
            moment_at(&rows, 1, 0, k),
            moment_at(&rows, 2, 0, k),
            get(&rf1, 2),
            get(&rf6, 2),
            get(&rf6, 0).map(f64::abs),
        ]
    });
    let xz = xz.unwrap_or([None; 6]);
    for (v, tag) in [([0, 0, -1], "frame-yz-sym"), ([0, 0, 1], "frame-yz-nonsym")] {
        let Some(r) = ctx.run(&models::frame_yz(v), tag, &q) else {
            continue;
        };
        let u5 = ctx.rec(&r, "R1-U5.txt");
        let rf1 = ctx.rec(&r, "R2-RF1.txt");
        let rf6 = ctx.rec(&r, "R2-RF6.txt");
        let rows: Vec<Option<Vec<f64>>> = [1, 5]
            .iter()
            .map(|e| ctx.rec(&r, &format!("R3-S{e}.txt")))
            .collect();
        let beam = ctx.rec(&r, "R3-S9.txt");
        let k = moment_index(&rows);
        let got = [
            get(&u5, 1),
            moment_at(&rows, 1, 0, k),
            moment_at(&rows, 2, 0, k),
            get(&rf1, 2),
            get(&rf6, 2),
            beam.as_deref()
                .and_then(|b| b31_point(b, 0))
                .map(|s| s[0].abs()),
        ];
        let what = [
            "sway along Y, mm (ref-05: along X)".to_string(),
            format!("|M| at the base y = 0, N*mm (S[{k}])"),
            format!("|M| at the base y = 6000, N*mm (S[{k}])"),
            "vertical reaction at the base y = 0, N (RF3)".to_string(),
            "vertical reaction at the base y = 6000, N (RF3)".to_string(),
            "|N| of the beam (S[0] of element 9; ref-05: |horizontal reaction| at node 6), N"
                .to_string(),
        ];
        for i in 0..got.len() {
            let Some(want) = xz[i] else {
                continue;
            };
            let ch = Check::new(
                "3",
                &format!("{tag} (beam v = {} {} {}): {}", v[0], v[1], v[2], what[i]),
                got[i],
                want,
                1e-5,
            )
            .note("against ref-05 in the XZ plane");
            ctx.report.add(if tag == "frame-yz-sym" {
                ch
            } else {
                ch.finding()
            });
        }
    }
    ctx.report.line("");
    ctx.report.table_from(from);
}

/// Item 4: springs.
pub fn item4(ctx: &mut Ctx) {
    ctx.report.line("## 4. Springs: Joint, Spring01, Spring02");
    ctx.report.line("");
    let q = RunOptions::quiet();
    let from = ctx.report.checks.len();
    if let Some(r) = ctx.run(models::SPRINGS_JOINT, "springs-joint", &q) {
        let u: Vec<Option<Vec<f64>>> = [2, 4, 6]
            .iter()
            .map(|n| ctx.rec(&r, &format!("R1-U{n}.txt")))
            .collect();
        let s: Vec<Option<Vec<f64>>> = [1, 2, 3]
            .iter()
            .map(|e| ctx.rec(&r, &format!("R2-S{e}.txt")))
            .collect();
        for (i, (dir, k)) in [("X", 1000.0), ("Y", 2000.0), ("Z", 3000.0)]
            .iter()
            .enumerate()
        {
            ctx.report.add(Check::new(
                "4",
                &format!("Joint, 1000 N along {dir}: displacement, mm"),
                get(&u[i], i),
                1000.0 / k,
                0.005,
            ));
            let off = u[i].as_ref().map(|v| {
                v.iter()
                    .take(3)
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, x)| x.abs())
                    .fold(0.0, f64::max)
            });
            ctx.report.add(
                Check::new(
                    "4",
                    &format!("Joint, 1000 N along {dir}: other components, mm"),
                    off,
                    0.0,
                    1e-9,
                )
                .scale(1.0),
            );
            ctx.report.add(Check::new(
                "4",
                &format!("Joint, 1000 N along {dir}: spring force, N (|S[{i}]|)"),
                get(&s[i], i).map(f64::abs),
                1000.0,
                0.005,
            ));
        }
    }
    if let Some(r) = ctx.run(models::REF06, "ref-06", &q) {
        let u6 = ctx.rec(&r, "R1-U6.txt");
        let s = ctx.rec(&r, "R2-S5.txt");
        ctx.report.add(Check::new(
            "4",
            "ref-06 settlement of the top, mm (-U3 of node 6)",
            get(&u6, 2).map(|v| -v),
            hand::ref06::settlement(),
            0.005,
        ));
        ctx.report.add(Check::new(
            "4",
            "ref-06 top displacement along X, mm (U1 of node 6)",
            get(&u6, 0),
            hand::ref06::sway(),
            0.005,
        ));
        ctx.report.add(Check::new(
            "4",
            "ref-06 spring force along X, N",
            get(&s, 0).map(f64::abs),
            hand::ref06::H,
            0.005,
        ));
        ctx.report.add(Check::new(
            "4",
            "ref-06 axial spring force, N",
            get(&s, 2).map(f64::abs),
            hand::ref06::N,
            0.005,
        ));
    }
    ctx.report.line("");
    ctx.report.table_from(from);
    ctx.report.line("Spring01 and Spring02 along X between node 1 (fixed) and node 2, k = 1000, 1000 N on node 2:");
    ctx.report.line("");
    let mut rows = vec![
        "| element | load along | exit | U of node 2 | log |".to_string(),
        "| --- | --- | --- | --- | --- |".to_string(),
    ];
    for kind in ["Spring01", "Spring02"] {
        for dir in ['X', 'Y', 'Z'] {
            let name = format!("{}-{}", kind.to_lowercase(), dir.to_ascii_lowercase());
            let model = models::spring_case(kind, dir);
            let Some(r) = ctx.run(&model, &name, &q) else {
                continue;
            };
            let u = r.recorder("R1-U2.txt").ok();
            let shown = match &u {
                None => "no file".to_string(),
                Some(v) if v.iter().all(|x| *x == 0.0) => {
                    "all zero: the load did not reach the node".to_string()
                }
                Some(v) => v.iter().map(|x| fmt_num(*x)).collect::<Vec<_>>().join(", "),
            };
            rows.push(format!(
                "| {kind} | {dir} | {} | {} | {} |",
                r.code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "signal".into()),
                shown,
                r.problems(2).join(" / ").replace('|', "/")
            ));
        }
    }
    ctx.report.line("");
    for l in rows {
        ctx.report.line(&l);
    }
    ctx.report.line("");
}

/// The checks of a pile cap model against the ref-09 hand values: node displacements, pile
/// forces, and how closely the pile heads follow the rigid motion of the node (`kin_tol`, mm).
fn pile_cap(ctx: &mut Ctx, r: &Run, tag: &str, kin_tol: f64) {
    let m = ctx.rec(r, "R1-U1.txt");
    let piles = [
        (11, 750.0, 750.0),
        (12, -750.0, 750.0),
        (13, -750.0, -750.0),
        (14, 750.0, -750.0),
    ];
    let pu: Vec<Option<Vec<f64>>> = piles
        .iter()
        .map(|(n, _, _)| ctx.rec(r, &format!("R1-U{n}.txt")))
        .collect();
    let ps: Vec<Option<Vec<f64>>> = (31..=34)
        .map(|e| ctx.rec(r, &format!("R2-S{e}.txt")))
        .collect();
    ctx.report.add(Check::new(
        "5",
        &format!("{tag} settlement of the node, mm (-U3)"),
        get(&m, 2).map(|v| -v),
        hand::ref09::settlement(),
        0.005,
    ));
    ctx.report.add(Check::new(
        "5",
        &format!("{tag} |rotation| of the node, rad (UR1)"),
        get(&m, 3).map(f64::abs),
        hand::ref09::rotation(),
        0.005,
    ));
    ctx.report.add(Check::new(
        "5",
        &format!("{tag} node displacement along X, mm (U1)"),
        get(&m, 0),
        hand::ref09::sway(),
        0.005,
    ));
    for (i, (n, _, y)) in piles.iter().enumerate() {
        let h = if *y > 0.0 {
            hand::ref09::reaction_high()
        } else {
            hand::ref09::reaction_low()
        };
        ctx.report.add(Check::new(
            "5",
            &format!("{tag} axial force of pile {n} (y = {y}), N"),
            get(&ps[i], 2).map(f64::abs),
            h,
            0.005,
        ));
        ctx.report.add(Check::new(
            "5",
            &format!("{tag} horizontal force of pile {n}, N"),
            get(&ps[i], 0).map(f64::abs),
            hand::ref09::shear_per_pile(),
            0.005,
        ));
    }
    // kinematics: u_pile = u_node + theta x r
    if let Some(mv) = m.as_ref() {
        for (i, (n, dx, dy)) in piles.iter().enumerate() {
            let want = [
                mv[0] - mv[5] * dy,
                mv[1] + mv[5] * dx,
                mv[2] + mv[3] * dy - mv[4] * dx,
            ];
            let dev = pu[i]
                .as_ref()
                .map(|v| (0..3).map(|k| (v[k] - want[k]).abs()).fold(0.0, f64::max));
            ctx.report.add(
                Check::new(
                    "5",
                    &format!("{tag} pile {n}: |u - (u_node + theta x r)|, mm"),
                    dev,
                    0.0,
                    kin_tol,
                )
                .scale(1.0),
            );
        }
    }
}

/// Item 5: rigid link of a pile cap (ref-09) and a column on a raft.
pub fn item5(ctx: &mut Ctx) {
    ctx.report
        .line("## 5. Rigid link of a separate pile cap (ref-09: mpc; ref-09-stiff: stiff B31) and a B31 column on an S4 raft");
    ctx.report.line("");
    let q = RunOptions::quiet();
    let from = ctx.report.checks.len();
    if let Some(r) = ctx.run(models::REF09, "ref-09", &q) {
        pile_cap(ctx, &r, "ref-09", 1e-6);
    }
    // The same cap with stiff B31 arms instead of mpc; the arms are flexible by about 6e-5 of
    // the springs, so the heads may leave the rigid motion by up to 0.5% of the settlement.
    if let Some(r) = ctx.run(models::REF09_STIFF, "ref-09-stiff", &q) {
        let tol = 0.005 * hand::ref09::settlement();
        pile_cap(ctx, &r, "ref-09-stiff", tol);
    }
    if let Some(r) = ctx.run(models::RAFT, "raft-column", &q) {
        let f: Vec<Option<f64>> = (401..=404)
            .map(|e| ctx.rec(&r, &format!("R2-S{e}.txt")))
            .map(|v| get(&v, 2).map(f64::abs))
            .collect();
        // 401 and 404 at x = -1500, 402 and 403 at x = +1500
        let side = |a: usize, b: usize| match (f[a], f[b]) {
            (Some(x), Some(y)) => Some((x + y) / 2.0),
            _ => None,
        };
        let neg = side(0, 3);
        let pos = side(1, 2);
        let (hi, lo, where_hi) = match (pos, neg) {
            (Some(p), Some(n)) if p >= n => (Some(p), Some(n), "x = +1500"),
            (Some(p), Some(n)) => (Some(n), Some(p), "x = -1500"),
            _ => (None, None, "-"),
        };
        ctx.report.add(
            Check::new(
                "5",
                "raft: spring force on the more loaded side, N",
                hi,
                hand::raft::reaction_high(),
                0.005,
            )
            .note(where_hi),
        );
        ctx.report.add(Check::new(
            "5",
            "raft: spring force on the other side, N",
            lo,
            hand::raft::reaction_low(),
            0.005,
        ));
        let total = f.iter().copied().sum::<Option<f64>>();
        ctx.report.add(Check::new(
            "5",
            "raft: sum of the four spring forces, N",
            total,
            hand::raft::N,
            0.005,
        ));
        for (e, v) in (401..=404).zip(f.iter()) {
            if (f[0].is_some() && f[1].is_some()) && (v.map(|x| x.is_nan()).unwrap_or(false)) {
                ctx.report.line(&format!("  - Joint {e}: NaN"));
            }
        }
        ctx.report.line("");
        let pairs: Vec<String> = (401..=404)
            .zip(f.iter())
            .map(|(e, v)| format!("{e}: {}", v.map(fmt_num).unwrap_or_else(|| "none".into())))
            .collect();
        ctx.report.line(&format!(
            "Spring forces (|Fz|, N), Joint 401/404 at x = -1500, 402/403 at x = +1500: {}",
            pairs.join("; ")
        ));
    }
    ctx.report.line("");
    ctx.report.table_from(from);
}

/// Reads the three modal files of a run with every reader; the first reader's results are
/// returned for the checks, and the readers are compared value by value.
fn modal_files(
    ctx: &mut Ctx,
    run: &Run,
    tag: &str,
) -> (
    Option<h5::Modal>,
    Option<Vec<h5::NodeElementForces>>,
    Option<Vec<f64>>,
) {
    let modal_path = run.work.join("R1-Modal.h5");
    let force_path = run.work.join("R2-ModalForce.h5");
    let eigen_path = run.work.join("Eigenvalue.h5");
    for (p, what) in [
        (&modal_path, "R1-Modal.h5"),
        (&force_path, "R2-ModalForce.h5"),
        (&eigen_path, "Eigenvalue.h5"),
    ] {
        if !p.is_file() {
            ctx.report.line(&format!("  - `{tag}`: no `{what}`"));
        }
    }
    let readers = h5::readers();
    let mut modal: Vec<(String, Result<h5::Modal, String>)> = Vec::new();
    let mut force: Vec<(String, Result<Vec<h5::NodeElementForces>, String>)> = Vec::new();
    let mut eig: Vec<(String, Result<Vec<f64>, String>)> = Vec::new();
    for r in &readers {
        let rd: &dyn Reader = r.as_ref();
        if modal_path.is_file() {
            modal.push((rd.name().into(), h5::read_modal(rd, &modal_path)));
        }
        if force_path.is_file() {
            force.push((rd.name().into(), h5::read_modal_force(rd, &force_path)));
        }
        if eigen_path.is_file() {
            eig.push((rd.name().into(), h5::read_eigenvalues(rd, &eigen_path)));
        }
    }
    for (name, res) in modal.iter() {
        if let Err(e) = res {
            ctx.report
                .line(&format!("  - `{tag}` R1-Modal.h5 with {name}: {e}"));
        }
    }
    for (name, res) in force.iter() {
        if let Err(e) = res {
            ctx.report
                .line(&format!("  - `{tag}` R2-ModalForce.h5 with {name}: {e}"));
        }
    }
    for (name, res) in eig.iter() {
        if let Err(e) = res {
            ctx.report
                .line(&format!("  - `{tag}` Eigenvalue.h5 with {name}: {e}"));
        }
    }
    // readers agree
    if modal.len() > 1 {
        if let (Ok(a), Ok(b)) = (&modal[0].1, &modal[1].1) {
            ctx.report.add(
                Check::new(
                    "6",
                    &format!(
                        "{tag}: R1-Modal.h5 identical in {} and {}",
                        modal[0].0, modal[1].0
                    ),
                    Some(if a == b { 0.0 } else { 1.0 }),
                    0.0,
                    0.0,
                )
                .scale(1.0),
            );
        }
    }
    let first_modal = modal.into_iter().next().and_then(|(_, r)| r.ok());
    let first_force = force.into_iter().next().and_then(|(_, r)| r.ok());
    let first_eig = eig.into_iter().next().and_then(|(_, r)| r.ok());
    (first_modal, first_force, first_eig)
}

fn freq_of_eigenvalue(l: f64) -> f64 {
    l.max(0.0).sqrt() / (2.0 * std::f64::consts::PI)
}

/// Frequencies of a modal run: the Modal file, else the eigenvalues, else the log.
fn frequencies(
    modal: &Option<h5::Modal>,
    eig: &Option<Vec<f64>>,
    log: &[f64],
) -> (Vec<f64>, &'static str) {
    if let Some(m) = modal {
        return (m.frequency.clone(), "R1-Modal.h5");
    }
    if let Some(e) = eig {
        return (
            e.iter().map(|l| freq_of_eigenvalue(*l)).collect(),
            "Eigenvalue.h5",
        );
    }
    (log.iter().map(|l| freq_of_eigenvalue(*l)).collect(), "log")
}

/// The checks shared by ref-11 and ref-12: HDF5 against the log and the eigenvalue file.
fn modal_consistency(
    ctx: &mut Ctx,
    tag: &str,
    freq: &[f64],
    src: &str,
    eig: &Option<Vec<f64>>,
    log: &(Vec<f64>, usize),
    acceptance: bool,
) {
    if src != "R1-Modal.h5" {
        return;
    }
    if let Some(e) = eig {
        let dev = freq
            .iter()
            .zip(e.iter())
            .map(|(f, l)| ((f - freq_of_eigenvalue(*l)) / f).abs())
            .fold(0.0, f64::max);
        let mut c = Check::new(
            "6",
            &format!(
                "{tag}: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference"
            ),
            Some(dev),
            0.0,
            1e-6,
        )
        .scale(1.0);
        if !acceptance {
            c = c.finding();
        }
        ctx.report.add(c);
    }
    let (vals, digits) = log;
    if !vals.is_empty() {
        let dev = freq
            .iter()
            .zip(vals.iter())
            .map(|(f, l)| ((f - freq_of_eigenvalue(*l)) / f).abs())
            .fold(0.0, f64::max);
        // half a unit of the last printed digit of the eigenvalue, halved again for the root
        let printed = 0.25 * 10f64.powi(1 - *digits as i32);
        let six = 0.5e-5;
        let tol = printed.max(six);
        let mut c = Check::new(
            "6",
            &format!("{tag}: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference"),
            Some(dev),
            0.0,
            tol,
        )
        .scale(1.0)
        .note(&format!("the log prints {digits} significant digits"));
        if !acceptance || *digits < 6 {
            c = c.finding();
        }
        ctx.report.add(c);
    } else {
        ctx.report
            .line(&format!("  - `{tag}`: no `Eigenvalues:` block in the log"));
    }
}

/// Items 6 and 7: modal recorders, HDF5 reading, ModalForceRecorder; rigid link in eigen.
pub fn item6(ctx: &mut Ctx) {
    ctx.report.line(
        "## 6-7. ModalRecorder, ModalForceRecorder and HDF5 (ref-11, ref-12, ref-09-stiff-modal)",
    );
    ctx.report.line("");
    let readers: Vec<&'static str> = h5::readers().iter().map(|r| r.name()).collect();
    ctx.report
        .line(&format!("Readers: {}.", readers.join(", ")));
    ctx.report.line("");
    let from = ctx.report.checks.len();
    let opt = RunOptions::with_log();
    // 4.3 has neither Modal nor ModalForce; there an unknown recorder is an error that stops
    // `analyze`, so their lines are left out and the frequencies come from Eigenvalue.h5.
    let old = ctx.sp.label.starts_with("4.3");
    let adapt = |m: &str| {
        if old {
            models::without_modal_recorders(m)
        } else {
            m.to_string()
        }
    };
    if old {
        ctx.report
            .line("- 4.3: the `Modal` and `ModalForce` recorder lines are left out of the models");
    }

    // ref-11
    if let Some(r) = ctx.run(&adapt(models::REF11), "ref-11", &opt) {
        let log = parse_eigen_log(&r.stdout);
        let (modal, force, eig) = modal_files(ctx, &r, "ref-11");
        let (freq, src) = frequencies(&modal, &eig, &log.0);
        for (i, h) in hand::ref11::frequencies().iter().enumerate() {
            ctx.report.add(Check::new(
                "6",
                &format!("ref-11 f{} from {src}, Hz", i + 1),
                freq.get(i).copied(),
                *h,
                0.01,
            ));
        }
        modal_consistency(ctx, "ref-11", &freq, src, &eig, &log, true);
        if let Some(m) = &modal {
            for (mode, dir) in [(0usize, "U1"), (1, "U2"), (2, "U3")] {
                let share = m
                    .directions
                    .get(dir)
                    .and_then(|(_, e)| e.get(mode))
                    .map(|e| e / hand::ref11::M);
                ctx.report.add(
                    Check::new(
                        "6",
                        &format!(
                            "ref-11 effective mass share of mode {} along {dir}",
                            mode + 1
                        ),
                        share,
                        1.0,
                        0.01,
                    )
                    .scale(1.0),
                );
            }
            // item 7: K*phi at the mass node equals omega^2 * m * phi
            if let Some(fs) = &force {
                ctx.report.add(Check::new(
                    "7",
                    "ref-11: modes in R2-ModalForce.h5",
                    Some(fs.len() as f64),
                    freq.len() as f64,
                    0.0,
                ));
                for mode in 0..freq.len().min(fs.len()).min(m.shapes.len()) {
                    let w2 = (2.0 * std::f64::consts::PI * freq[mode]).powi(2);
                    let dev = match (fs[mode].0.get(&5), m.shapes[mode].get(&5)) {
                        (Some(kf), Some(phi)) => {
                            let scale = (0..3)
                                .map(|k| (w2 * hand::ref11::M * phi[k]).abs())
                                .fold(0.0, f64::max);
                            Some(
                                (0..3)
                                    .map(|k| (kf[k] - w2 * hand::ref11::M * phi[k]).abs())
                                    .fold(0.0, f64::max)
                                    / scale,
                            )
                        }
                        _ => None,
                    };
                    ctx.report.add(
                        Check::new(
                            "7",
                            &format!(
                                "ref-11 mode {}: |K*phi - omega^2*m*phi| at node 5, relative",
                                mode + 1
                            ),
                            dev,
                            0.0,
                            1e-6,
                        )
                        .scale(1.0),
                    );
                    let elems = fs[mode].1.len();
                    let sizes: Vec<usize> = fs[mode].1.values().map(Vec::len).collect();
                    ctx.report.line(&format!(
                        "  - ref-11 mode {}: {} element datasets in `Mode {}/Elements`, sizes {:?}; {} node datasets",
                        mode + 1,
                        elems,
                        mode + 1,
                        sizes,
                        fs[mode].0.len()
                    ));
                }
            }
        }
    }

    // ref-12 with the rigid link (mpc), with a stiff truss tie, and the single-column fallback
    for (model, tag, acceptance) in [
        (models::REF12, "ref-12", false),
        (models::REF12_TRUSS, "ref-12-truss", false),
        (models::REF12_SINGLE, "ref-12-single", true),
    ] {
        if let Some(r) = ctx.run(&adapt(model), tag, &opt) {
            let log = parse_eigen_log(&r.stdout);
            let (modal, _force, eig) = modal_files(ctx, &r, tag);
            let (freq, src) = frequencies(&modal, &eig, &log.0);
            let mk = |c: Check| if acceptance { c } else { c.finding() };
            for (i, h) in hand::ref12::frequencies().iter().enumerate() {
                ctx.report.add(mk(Check::new(
                    "6",
                    &format!("{tag} f{} from {src}, Hz", i + 1),
                    freq.get(i).copied(),
                    *h,
                    0.01,
                )));
            }
            modal_consistency(ctx, tag, &freq, src, &eig, &log, acceptance);
            if let Some(m) = &modal {
                if let Some((p, e)) = m.directions.get("U1") {
                    for i in 0..2 {
                        ctx.report.add(mk(Check::new(
                            "6",
                            &format!("{tag} |participation factor| of mode {}, t^0.5", i + 1),
                            p.get(i).map(|x| x.abs()),
                            hand::ref12::participation()[i],
                            0.01,
                        )));
                        ctx.report.add(mk(Check::new(
                            "6",
                            &format!("{tag} effective mass of mode {}, t", i + 1),
                            e.get(i).copied(),
                            hand::ref12::effective_masses()[i],
                            0.01,
                        )
                        .scale(2.0 * hand::ref12::M)));
                    }
                }
            }
        }
    }
    // The pile cap of ref-09 tied by stiff B31 arms, in a frequency step: the stiff elements
    // that replace mpc must work where mpc crashes.
    let tag = "ref-09-stiff-modal";
    if let Some(r) = ctx.run(&adapt(models::REF09_STIFF_MODAL), tag, &opt) {
        let log = parse_eigen_log(&r.stdout);
        let (modal, _force, eig) = modal_files(ctx, &r, tag);
        let (freq, src) = frequencies(&modal, &eig, &log.0);
        for (i, h) in hand::ref09::frequencies().iter().enumerate() {
            ctx.report.add(Check::new(
                "6",
                &format!("{tag} f{} from {src}, Hz", i + 1),
                freq.get(i).copied(),
                *h,
                0.01,
            ));
        }
        modal_consistency(ctx, tag, &freq, src, &eig, &log, true);
    }
    ctx.report.line("");
    ctx.report.table_from(from);
}

/// Item 8: two runs in a row, byte comparison of the recorder files, in four modes.
pub fn item8(ctx: &mut Ctx) {
    ctx.report
        .line("## 8. Repeatability: the same model twice, recorder files compared byte by byte");
    ctx.report.line("");
    let one = vec![
        ("OMP_NUM_THREADS".to_string(), "1".to_string()),
        ("OPENBLAS_NUM_THREADS".to_string(), "1".to_string()),
        ("MKL_NUM_THREADS".to_string(), "1".to_string()),
    ];
    let mut modes: Vec<(&str, RunOptions)> = vec![
        ("default", RunOptions::quiet()),
        (
            "OMP/OPENBLAS/MKL_NUM_THREADS=1",
            RunOptions {
                env: one.clone(),
                ..RunOptions::quiet()
            },
        ),
        (
            "same + set num_threads 1",
            RunOptions {
                env: one.clone(),
                prelude: vec!["set num_threads 1".into()],
                ..RunOptions::quiet()
            },
        ),
    ];
    if which("taskset") {
        modes.push((
            "same + taskset -c 0",
            RunOptions {
                env: one,
                prelude: vec!["set num_threads 1".into()],
                wrap: vec!["taskset".into(), "-c".into(), "0".into()],
                ..RunOptions::quiet()
            },
        ));
    } else {
        ctx.report
            .line("- `taskset` not found: the one-CPU mode is skipped");
    }
    let mut table = vec![
        "| model | mode | two runs identical | first differing file | time 1, s | time 2, s | same as default |".to_string(),
        "| --- | --- | --- | --- | --- | --- | --- |".to_string(),
    ];
    let from = ctx.report.checks.len();
    for (model, tag) in [
        (models::REF02, "ref-02"),
        (models::REF05, "ref-05"),
        (models::RAFT, "raft-column"),
    ] {
        let mut any_identical = false;
        let mut default_run: Option<Run> = None;
        for (mi, (mode, opt)) in modes.iter().enumerate() {
            let a = ctx.run(model, &format!("repeat-{tag}-m{mi}-a"), opt);
            let b = ctx.run(model, &format!("repeat-{tag}-m{mi}-b"), opt);
            let (Some(a), Some(b)) = (a, b) else { continue };
            let diff = compare_recorders(&a, &b);
            if diff.is_none() {
                any_identical = true;
            }
            let vs_default = match &default_run {
                None => "-".to_string(),
                Some(d) => match compare_recorders(d, &a) {
                    None => "yes".into(),
                    Some(f) => format!("no ({f})"),
                },
            };
            table.push(format!(
                "| {tag} | {mode} | {} | {} | {:.3} | {:.3} | {vs_default} |",
                if diff.is_none() { "yes" } else { "**no**" },
                diff.clone().unwrap_or_else(|| "-".into()),
                a.seconds,
                b.seconds
            ));
            if mi == 0 {
                default_run = Some(a);
            }
        }
        if tag != "raft-column" {
            ctx.report.add(Check::new(
                "8",
                &format!("{tag}: some mode gives identical files"),
                Some(if any_identical { 1.0 } else { 0.0 }),
                1.0,
                0.0,
            ));
        }
    }
    ctx.report.line("");
    for l in table {
        ctx.report.line(&l);
    }
    ctx.report.line("");
    ctx.report.table_from(from);
}

fn which(cmd: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| Path::new(&d).join(cmd).is_file()))
        .unwrap_or(false)
}

/// Relative error of a vector against the expected one.
fn off(got: Option<&[f64]>, want: &[f64]) -> Option<f64> {
    let got = got?;
    let d: f64 = want.iter().zip(got).map(|(w, g)| (g - w).powi(2)).sum();
    let n: f64 = want.iter().map(|w| w * w).sum();
    Some((d / n).sqrt())
}

/// Item 9: EB31OS, the elastic beam with true torsion: alone, in a grid, in a whole house.
pub fn item9(ctx: &mut Ctx) {
    ctx.report
        .line("## 9. A beam with true torsion: EB31OS alone, in a grid and in a whole house");
    ctx.report.line("");
    let q = RunOptions::quiet();

    ctx.report.line(
        "Cantilevers of section B: 10 kN and a torque of 1 kN*m at the tip. `BEAMS` of the first element: N; Mz at \
         its two ends; My at both; torsion at both; the last two (warping) are not compared.",
    );
    ctx.report.line("");
    let from = ctx.report.checks.len();
    for c in models::AXIS_CASES.iter() {
        if !models::b3dl_symmetric(c.dir.map(f64::from), c.v.map(f64::from)) {
            continue;
        }
        let name = models::axis_name(c).replace("axes-", "os-");
        let Some(r) = ctx.run(&models::os_axis_case(c), &name, &q) else {
            continue;
        };
        let u = ctx.rec(&r, "R1-U5.txt");
        let row = ctx.rec(&r, "R2-BEAMS1.txt");
        let (want_u, want_r, want_row) = models::os_axis_expected(c);
        for (what, got, want) in [
            (
                "tip displacement",
                u.as_ref().and_then(|v| v.get(0..3)),
                &want_u[..],
            ),
            (
                "tip rotation with the twist",
                u.as_ref().and_then(|v| v.get(3..6)),
                &want_r[..],
            ),
            (
                "`BEAMS` of element 1",
                row.as_ref().and_then(|v| v.get(0..7)),
                &want_row[..],
            ),
        ] {
            let shown = |v: &[f64]| v.iter().map(|x| fmt_num(*x)).collect::<Vec<_>>().join(", ");
            ctx.report.add(
                Check::new(
                    "9",
                    &format!("EB31OS {}: {what}, relative error", c.label),
                    off(got, want),
                    0.0,
                    1e-6,
                )
                .scale(1.0)
                .note(&format!(
                    "suanPan {}; theory {}",
                    got.map(shown).unwrap_or_else(|| "none".into()),
                    shown(want)
                )),
            );
        }
    }
    ctx.report.line("");
    ctx.report.table_from(from);

    ctx.report.line(
        "Grid: a cross beam on the middle of a main beam, 100 kN where they meet. The torsion of the main beam is what \
         bends the end of the cross beam. All bars of a node share the warping freedom, so the two elements at the \
         joint twist less easily: by 1/72 of the half of the main beam in 8 elements.",
    );
    ctx.report.line("");
    let from = ctx.report.checks.len();
    let n = 8;
    let (w, turn) = hand::grid::joint(1.0);
    let torsion = hand::grid::torsion(1.0);
    if let Some(r) = ctx.run(&models::grid(n, true), "os-grid", &q) {
        let u = ctx.rec(&r, &format!("R1-U{}.txt", n + 1));
        let left = ctx.rec(&r, &format!("R2-BEAMS{n}.txt"));
        let right = ctx.rec(&r, &format!("R2-BEAMS{}.txt", n + 1));
        let cross = ctx.rec(&r, &format!("R2-BEAMS{}.txt", 2 * n + 1));
        ctx.report.add(Check::new(
            "9",
            "grid, EB31OS: settlement of the joint, mm (-U3)",
            get(&u, 2).map(|v| -v),
            w,
            0.005,
        ));
        ctx.report.add(Check::new(
            "9",
            "grid, EB31OS: turn of the joint, rad (UR1)",
            get(&u, 3),
            turn,
            0.005,
        ));
        for (what, v) in [
            ("left", get(&left, 6).map(f64::abs)),
            ("right", get(&right, 5).map(f64::abs)),
        ] {
            ctx.report.add(Check::new(
                "9",
                &format!("grid, EB31OS: torsion in the {what} half of the main beam, N*mm"),
                v,
                torsion.abs(),
                0.02,
            ));
        }
        ctx.report.add(Check::new(
            "9",
            "grid, EB31OS: moment at the end of the cross beam, N*mm (twice the torsion)",
            get(&cross, 3).map(f64::abs),
            2.0 * torsion.abs(),
            0.02,
        ));
    }
    if let Some(r) = ctx.run(&models::grid(n, false), "b31-grid", &q) {
        let u = ctx.rec(&r, &format!("R1-U{}.txt", n + 1));
        let cross = ctx.rec(&r, &format!("R2-S{}.txt", 2 * n + 1));
        ctx.report.add(
            Check::new(
                "9",
                "grid, B31: turn of the joint, rad (UR1)",
                get(&u, 3),
                turn,
                0.005,
            )
            .finding()
            .note("the torsion of B31 is rigid"),
        );
        ctx.report.add(
            Check::new(
                "9",
                "grid, B31: moment at the end of the cross beam, N*mm",
                cross
                    .as_deref()
                    .and_then(|s| b31_point(s, 0))
                    .map(|s| s[2].abs()),
                2.0 * torsion.abs(),
                0.02,
            )
            .finding(),
        );
    }
    ctx.report.line("");
    ctx.report.table_from(from);

    house(ctx);
}

/// The numbers of a run of the house in the order of its answers.
fn house_values(ctx: &mut Ctx, r: &Run, answers: &[models::Answer]) -> Vec<Option<f64>> {
    let mut rows: std::collections::BTreeMap<String, Option<Vec<f64>>> =
        std::collections::BTreeMap::new();
    let mut out = Vec::new();
    for a in answers {
        let file = match a.kind.as_str() {
            "U" => format!("R1-U{}.txt", a.tag),
            "S" | "M" => format!("R2-S{}.txt", a.tag),
            _ => format!("R3-BEAMS{}.txt", a.tag),
        };
        let row = rows
            .entry(file.clone())
            .or_insert_with(|| ctx.rec(r, &file));
        out.push(match a.kind.as_str() {
            "M" => row
                .as_deref()
                .and_then(|v| models::s4_moment(v, models::HOUSE_SLAB))
                .map(|m| m[a.at]),
            _ => get(row, a.at),
        });
    }
    out
}

/// The whole house of models/house.sp: with EB31OS, with B31, and its frequencies.
fn house(ctx: &mut Ctx) {
    let q = RunOptions::quiet();
    let answers = models::house_answers();
    let of = |k: &str| match k {
        "U" => "settlements of the slabs, mm",
        "S" => "forces of the piles, N",
        "BEAMS" => "end forces of the beams and columns, N and N*mm",
        _ => "moments of the slabs, N*mm per mm",
    };
    ctx.report.line(
        "A whole house (`models/house.sp`): 1134 nodes, 523 bars, 850 plates, 57 piles. The numbers of suanPan stand \
         against the same formulas written again apart from it (the largest difference of a kind over its largest \
         number) and against a separate calculation with other plates and bars.",
    );
    ctx.report.line("");
    let from = ctx.report.checks.len();
    let mut table = Vec::new();
    for (model, name, b31) in [
        (models::HOUSE.to_string(), "house", false),
        (models::house_b31(), "house-b31", true),
    ] {
        let Some(r) = ctx.run(&model, name, &q) else {
            continue;
        };
        let used: Vec<models::Answer> = answers
            .iter()
            .filter(|a| a.kind != "F" && !(b31 && a.kind == "BEAMS"))
            .cloned()
            .collect();
        let got = house_values(ctx, &r, &used);
        for kind in ["U", "S", "BEAMS", "M"] {
            let rows: Vec<(&models::Answer, Option<f64>)> = used
                .iter()
                .zip(got.iter().copied())
                .filter(|(a, _)| a.kind == kind)
                .collect();
            if rows.is_empty() {
                continue;
            }
            // BEAMS holds forces and moments: each number is measured against its own kind
            let force = |a: &models::Answer| a.kind == "BEAMS" && a.at == 0;
            let want = |a: &models::Answer| if b31 { a.b31 } else { a.formulas };
            let largest = |a: &models::Answer, pick: &dyn Fn(&models::Answer) -> f64| {
                rows.iter()
                    .filter(|(x, _)| force(x) == force(a))
                    .map(|(x, _)| pick(x).abs())
                    .fold(0.0, f64::max)
            };
            let worst = |pick: &dyn Fn(&models::Answer) -> f64| -> Option<f64> {
                rows.iter().try_fold(0.0f64, |m, (a, g)| {
                    g.map(|g| m.max((g - pick(a)).abs() / largest(a, pick)))
                })
            };
            let c = Check::new(
                "9",
                &format!("{name}, {}: against the formulas", of(kind)),
                worst(&want),
                0.0,
                1e-5,
            )
            .scale(1.0);
            ctx.report.add(if b31 { c.finding() } else { c });
            ctx.report.add(
                Check::new(
                    "9",
                    &format!("{name}, {}: against the separate calculation", of(kind)),
                    worst(&|a| a.separate),
                    0.0,
                    match kind {
                        "U" | "S" => 0.01,
                        "BEAMS" => 0.03,
                        _ => 0.08,
                    },
                )
                .scale(1.0)
                .finding(),
            );
        }
        if !b31 {
            let load: f64 = models::HOUSE
                .lines()
                .filter(|l| l.starts_with("cload ") && l.contains(" U3 "))
                .filter_map(|l| l.split_whitespace().nth(3)?.parse::<f64>().ok())
                .sum();
            let piles: Option<f64> = used
                .iter()
                .zip(&got)
                .filter(|(a, _)| a.kind == "S")
                .map(|(_, g)| *g)
                .sum();
            ctx.report.add(Check::new(
                "9",
                "house: the forces of all piles together, N (the loads)",
                piles,
                load,
                1e-6,
            ));
            for (a, g) in used.iter().zip(&got) {
                if a.kind != "S" {
                    table.push(format!(
                        "| {} | {} | {} | {} |",
                        a.what,
                        g.map(fmt_num).unwrap_or_else(|| "none".into()),
                        fmt_num(a.formulas),
                        fmt_num(a.separate)
                    ));
                }
            }
        }
    }
    let limited = RunOptions {
        wrap: vec!["timeout".into(), "600".into()],
        ..RunOptions::with_log()
    };
    if let Some(r) = ctx.run(&models::house_modal(), "house-modal", &limited) {
        let log = parse_eigen_log(&r.stdout);
        let file = r.work.join("Eigenvalue.h5");
        let eig = h5::readers()
            .first()
            .and_then(|rd| h5::read_eigenvalues(rd.as_ref(), &file).ok());
        let (freq, src) = frequencies(&None, &eig, &log.0);
        for (i, a) in answers.iter().filter(|a| a.kind == "F").enumerate() {
            ctx.report.add(
                Check::new(
                    "9",
                    &format!("house, {}, from {src}, Hz", a.what),
                    freq.get(i).copied(),
                    a.formulas,
                    1e-4,
                )
                .note(&format!("separate calculation {}", fmt_num(a.separate)))
                .finding(),
            );
        }
    }
    ctx.report.line("");
    ctx.report.table_from(from);
    ctx.report
        .line("| the house with EB31OS | suanPan | formulas | separate calculation |");
    ctx.report.line("| --- | --- | --- | --- |");
    for l in table {
        ctx.report.line(&l);
    }
    ctx.report.line("");
}
