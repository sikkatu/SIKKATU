# S-SUANPAN: suanPan on the tablet

Status: done. On the tablet (aarch64, glibc 2.39, PRoot) every acceptance check passed on both
builds of the first run: 76 on the 4.3 release, 89 on the `bf64343` build. The decisions are at
the end.

Since 2026-12-10 the build is suanPan 4.4 (commit `01880e6`, `third_party/suanpan.rev`). For the
parts the decisions rest on, its sources are those of `bf64343`: `B3DL.cpp`, `MPC.cpp`,
`Joint.cpp`, `Spring01.cpp`, `Spring02.cpp`, `T3D2.cpp` and `LineUDL.cpp` are unchanged, `Arnoldi`
still hands the eigensolver K and M only, and the recorders changed for MPI runs only. On 4.4
every acceptance check passed on the tablet and on both CI runners: 121 on `01880e6` and 107 on
the 4.3 release (no modal recorders there). `out/run.aarch64.md` is that tablet report. The
numbers below are from the first run on `bf64343`; where 4.4 gave something new, it is said.

Probe: `spikes/suanpan` (outside the workspace). On the tablet, one command:

```text
bash spikes/suanpan/run.sh
```

It fetches the official 4.3 release for the architecture and the CI build of the commit in
`third_party/suanpan.rev`, checks the sha256 of both, prints version, size and `ldd` of both,
runs every model on both and writes `out/run.<arch>.md`. A cached archive whose sha256 differs
from `third_party/suanpan.sha256` is downloaded again. `SUANPAN_43=DIR` and `SUANPAN_DEV=DIR` use
folders already on the machine. Nothing is done by hand.

CI:

- `ci.yml`, job `spike-suanpan`: the probe's own tests (hand numbers, model text, recorder and
  log parsing, HDF5 fixtures) with `hdf5-pure` and with `hdf5-metno`.
- `suanpan.yml`: builds the commit of `third_party/suanpan.rev` on `ubuntu-24.04` (x86_64) and
  `ubuntu-24.04-arm` (aarch64), glibc 2.39 on both, as on the tablet. `bundle.sh` puts every
  shared library except the C library next to the binary with `RPATH=$ORIGIN`. The build is made
  once: the archives, their sha256 and the source (GPL-3.0) go to the prerelease
  `suanpan-<first 7 characters of the commit>` and are never replaced there. `pin.sh` then writes
  their sha256 to `third_party/suanpan.sha256`. Later runs download the archives, check them
  against that file and run the probe on both runners against 4.3 and the build.
- Both workflows end with the job `evidence` (`.github/ci-evidence.sh`). It puts the result of
  every job, the end of each job's log and, for `suanpan`, the probe reports on the branch
  `ci-evidence`. Anyone can read it with `git fetch origin ci-evidence`, without a GitHub login.

Units in every model: N, mm, MPa, t, s.

## Models

| file | what | hand values |
| --- | --- | --- |
| `models/ref-01.sp` | cantilever, 4 B31 | tip 0.960 mm; M at the support 30.0 kN*m; reaction 10.0 kN |
| `models/ref-02.sp` | beam on two supports, 16 B31, `lineudl3d` | mid-span 1.800 mm; M 45.0 kN*m; reactions 30.0 kN |
| `models/ref-02-n4.sp` | the same with 4 B31 | finding: lumped loads give 1.710 mm |
| `models/ref-02-cons.sp` | 4 B31, consistent nodal loads with end moments | finding |
| `models/ref-05.sp` | portal frame | sway 0.547 mm; base 17.78, top 12.22 kN*m; 10.0 kN; 2% |
| `models/ref-06.sp` | column on a `Joint` spring | 4.250 mm; 7.625 mm |
| `models/springs-joint.sp` | `Joint`, 1000 N along X, Y, Z | 1.0; 0.5; 0.3333 mm |
| `models/ref-09.sp` | pile cap: rigid link by `mpc`, four `Joint` springs | 2.000 mm; 8.889e-4 rad; 266.667 / 133.333 kN; 1.000 mm |
| `models/ref-09-stiff.sp` | the same cap tied to the pile heads by stiff B31 (E = 3e8 MPa) | the same |
| `models/ref-09-stiff-modal.sp` | that cap with 10.0 t on the node, frequency step | 14.2353 (X, Y); 31.8310 Hz |
| `models/raft-column.sp` | B31 column on an S4 plate on four corner springs | 141.667 / 108.333 kN |
| `models/ref-11.sp` | cantilever with a point mass; Modal, ModalForce, Eigen recorders | 6.892; 11.486; 137.83 Hz; 100% masses |
| `models/ref-12.sp` | two-storey shear frame, floors tied by `mpc` | 5.246; 13.734 Hz; 6.155 / 1.453; 37.889 / 2.111 t (finding: suanPan crashes) |
| `models/ref-12-truss.sp` | the same, floors tied by a stiff `T3D2` | the same |
| `models/ref-12-single.sp` | the same with one 800 x 400 column, no link | the same |
| `models/house.sp` | the frame of a whole house: `EB31OS`, S4, stiff B31 arms, 57 `Joint` piles (item 9) | `models/house.expected.tsv` |

The probe writes the rest itself (`src/models.rs`): the 12 runs of the sign table, the 10
cantilevers of the axes table and ref-05 turned into the YZ plane twice (item 3), the
Spring01/Spring02 attempts (item 4), and the cantilevers, the grid and the two other forms of the
house of item 9.

Rules every model follows:

- `analyze` alone refuses to run after any warning or error (`Toolbox/command.cpp`), and every
  small model gets one: "the storage requirement for the banded matrix is larger than that of a
  full matrix". The models use `analyze ignore-warning`: errors still stop the step, and the
  warnings stay in the log.
- The exit code does not tell success. A step that stops on an error (a singular system in
  `spring01-y`) still exits 0; a crash ends with a signal (11). The probe reads the log for
  `[ERROR]` lines and checks that every recorder file it needs exists.
- `-np` hides every warning and error, not only progress output. The probe runs with `-nu -nc`
  and reads the log. For ref-01 and ref-02 it checks that `-nu -nc -np` writes the same recorder
  files (it does).
- A `Joint` gives its nodes no DOF labels. On a node that only Joints touch, `fix`, `cload` and
  `mpc` find nothing, so the system is singular or unloaded. Such a node gets a zero mass
  (`mass tag node 0 1 2 3`), which labels U1, U2, U3. The test
  `every_joint_node_has_labelled_dofs` guards it.
- Every B31 uses an orientation vector that keeps the B3DL direction matrix symmetric (item 3):
  for a member along the unit vector `x`, `n = (x + e1)/|x + e1|` and `v = 2*(n.e3)*n - e3`; for
  `x = -e1`, `v = e3`. Along +X this gives `0 0 1`, along +Y `0 0 -1`, along +Z `1 0 0`. The test
  `every_b31_has_a_symmetric_b3dl_matrix` guards the committed models, and
  `symmetric_orientation_rule` the rule itself.

## Results

Tablet, build `bf64343`; the 4.3 release gives the same numbers wherever it has the feature.

1. **Installation.**

   | | release 4.3 | CI build `bf64343` |
   | --- | --- | --- |
   | version printed | 4.3.0 | 4.3.1 |
   | folder | 60 MB | 50 MB |
   | RUNPATH | `/../lib` | `$ORIGIN` |
   | `ldd` of the bare binary | `libtbb.so.12` not found | nothing missing |
   | newest glibc symbol | `GLIBC_2.39` | `GLIBC_2.38` |
   | how it runs | only through `suanPan.sh` (sets `LD_LIBRARY_PATH`) | directly |

   The 4.3 RUNPATH lost `$ORIGIN`: suanPan's `Script/linux-patcher.sh` calls
   `patchelf --set-rpath "$ORIGIN/../lib"` in double quotes. `bundle.sh` quotes it correctly. The
   build takes 654 s on the aarch64 runner. suanPan's `CHANGELOG.md` lists `ModalRecorder` and
   `ModalForceRecorder` under 4.4. Commit `bf64343` ("Add MKL guard", 2026-11-25) has both.
2. **ref-01, ref-02.** ref-01 is exact: 0.960 mm, 30.0 kN*m, 10.0 kN, and 10.0 kN shear from the
   moment slope of every element. ref-02 with 16 B31: mid-span -0.312%, moments exact, reactions
   30.0 kN. `Node RF` is the sum of the element forces at the node, so at a support it also holds
   the load lumped there (28.125 kN): the reaction is RF minus that load. ref-05 is within 2%
   (sway +1.40%; the hand formula ignores axial strain). `lineudl3d` lumps q*le/2 of every
   segment on its two nodes, without moments, so the mid-span deflection is 1 - 0.8/n^2 of the
   exact one: -5.000% with 4 sub-elements (ref-02-n4), -0.31% with 16; the nodal moments stay
   exact. Consistent nodal loads (end moments +-q*le^2/12) give exact deflections for any n
   (ref-02-cons), but the B31 moments then come from nodal displacements only and are off by
   q*le^2/12 (+4.167%).
3. **B31 output, signs and axes.** `Element S` gives, for each of the 6 Lobatto points from node
   i to node j, `[N, M1, M2]`; no shear, no torsion. With a load at the tip of a cantilever along
   +X (local axes = global), S at the support:

   | load at the tip | S[0] = N | S[1] = M about local z | S[2] = M about local y |
   | --- | --- | --- | --- |
   | +Fx | +Fx (tension +) | 0 | 0 |
   | +Fy | 0 | +Fy*L | 0 |
   | +Fz | 0 | 0 | -Fz*L |
   | +Mz | 0 | +Mz | 0 |
   | +My | 0 | 0 | +My |
   | +Mx | 0 | 0 | 0 |

   So S[1] and S[2] are the moments about local z and y of everything beyond the section
   (r x F + M), and every sign flips with the load. Shear comes from the slope of S or from RF.
   B31 sets its torsional stiffness to 1e3 times its largest bending or axial term: the tip twist
   is 8.0e-9 rad against 8.5e-5 for T*L/(G*J), so torsion is not physical.

   Axes (`B3DL`): x runs from node i to node j, y = normalise(v x x), z = x x y. `B3DL.cpp` builds
   the direction matrix with these axes as columns and applies it to global vectors where its
   transpose is due; that is right only when the matrix is symmetric. The first tablet run
   confirmed it: along +X with `0 0 1` and along +Z with `1 0 0` everything is exact; along +Y
   with `0 0 1` the deflection is right but the rotation has the wrong sign (UR1 = -4.8e-4
   against +4.8e-4); along +Z with `0 1 0` a sideways load meets the axial stiffness (0.00667 mm
   instead of 0.960) and an axial load the bending stiffness (2.667 mm instead of 0.00667). The
   axes table now compares the whole tip displacement and rotation with beam theory for ten
   cantilevers along X, Y, Z and the inclined 1 2 2, each with a symmetric and a non-symmetric
   vector, and ref-05 turned into the YZ plane must give the numbers of ref-05 in XZ: acceptance
   for the symmetric vectors, a finding for the others.

   On 4.4 the YZ frame with the non-symmetric vector gave the sway and base moments of ref-05 as
   well, to the last digit: the wrong matrix turns the beam's shear and axial force, and sway and
   base moments hardly feel that. The YZ frame now also compares the vertical reactions at both
   bases (RF3) and the beam's axial force (S[0] of the first beam element, which by statics is
   the horizontal reaction of the unloaded column); these are the numbers the wrong matrix moves.
4. **Springs.** `Joint` is the three-direction spring: one `Elastic1D` per DOF in global axes,
   zero length allowed; 1000 N gives 1.0, 0.5 and 0.3333 mm along X, Y, Z, and ref-06 is exact.
   `Spring01` and `Spring02` are two-node axial springs along the line of their nodes with U1, U2
   only: along that line Spring01 gives 1.0 mm; across it the system is singular (Y) or the load
   finds no DOF (Z). `Spring02` takes a strain-stress material and divides its stiffness by L^2
   (`Spring02.cpp`): 1e6 mm along X.
5. **Rigid link and raft.** suanPan has no rigid-body constraint. `mpc` writes linear rows
   sum(weight*u) = 0 with Lagrange multipliers: u_head = u_node + theta x r for every pile head,
   with `set symm_mat false` as in suanPan's own example. The Newton solver first solves with the
   stiffness alone (`Solver/Newton.cpp`), so the stiffness without the links must not be
   singular: in ref-09 a very soft B31 (E = 0.01 MPa) hangs the rigid node from a fixed point.
   ref-09 is exact: 2.000 mm, 8.889e-4 rad, 266.667 / 133.333 kN per pile, 20.0 kN horizontal,
   and every pile head follows the rigid motion within 3.4e-9 mm. In a frequency step `mpc`
   crashes suanPan (signal 11) on both builds: ref-12 writes nothing. A stiff `T3D2` tie
   (ref-12-truss) or the single column (ref-12-single) gives the hand answers.

   Stiff elements instead of `mpc` (added after the first tablet run): ref-09-stiff ties the node
   to the pile heads by four B31 arms with E = 3e8 MPa; an arm's flexibility is 6e-5 of the axial
   pile spring, so the hand values hold within 0.5% and the heads follow the rigid motion within
   0.5% of the settlement. ref-09-stiff-modal runs the same cap in a frequency step, where `mpc`
   crashes. Both are acceptance checks. On 4.4 (tablet): settlement 2.00012 mm (+0.006%), every
   force exact, the pile heads within 1.7e-4 mm of the rigid motion; ref-09-stiff-modal 14.2352,
   14.2352 and 31.8300 Hz against 14.2353, 14.2353 and 31.8310 (-0.003% at most). `mpc` in a
   frequency step still crashes on 4.4 (ref-12, signal).

   Column and raft: S4 has six DOFs per node, like B31, so a shared node carries the column
   moment into the plate. The drilling rotation UR3 has no stiffness when all nodes turn alike,
   so the raft holds UR3 of one node. The spring forces are those of the hand calculation,
   141.667 kN on the side of the moment and 108.333 kN on the other, 500.0 kN in all.
6. **HDF5 (`ModalRecorder`).** Every dataset is native double, shape `[n, 1]`:
   - `R{T}-Modal.h5`: `Frequency`; one group per direction (`ParticipationFactor`,
     `EffectiveMass`); `Mode i/N{node}`;
   - `R{T}-ModalForce.h5`: `Mode i/Nodes/N{node}` and `Mode i/Elements/E{element}` (12 values
     for a B31);
   - `Eigenvalue.h5` (fixed name).

   `hdf5-pure` 0.48.0 reads them on the tablet (there is no libhdf5 there); in CI it reads
   fixtures written by libhdf5 value for value like `hdf5-metno` 0.15.3 (0.15.5 since
   RUSTSEC-2026-0719, the same values). ref-11: 6.89161, 11.4860 and 137.832 Hz, identical to
   `Eigenvalue.h5`; effective mass shares 1.0. The log
   (`peek eigenvalue`) prints Armadillo's default format, 5 significant digits (3.2e-6 relative
   difference), so the six-digit check is against `Eigenvalue.h5`. ref-12-truss and
   ref-12-single: 5.24604 and 13.7343 Hz, participation factors 6.15537 and 1.45309, effective
   masses 37.8885 and 2.11146 t. In 4.3 `Modal` and `ModalForce` are unknown recorders, which is
   an error that stops `analyze`; there the frequencies come from `Eigenvalue.h5` only.
7. **`ModalForceRecorder`** works on `bf64343` (4.4 changed it for MPI runs only): K*phi per
   node and K_e*phi_e per element in global axes; at the mass node of ref-11,
   K*phi = omega^2*m*phi within 7e-10 for the three modes.
8. **Threads.** ref-02, ref-05 and raft-column twice in each of four modes (default;
   `OMP_NUM_THREADS`, `OPENBLAS_NUM_THREADS`, `MKL_NUM_THREADS` = 1; the same plus
   `set num_threads 1`; the same plus `taskset -c 0`): the plain recorder files are identical
   byte for byte between the two runs and across all modes. On the first run the default was
   the fastest (0.58-0.76 s against 0.82-0.88 s); on 4.4 every run takes 0.05-0.15 s and no mode
   is faster every time. Assembly goes by graph colours, so the order of the sums
   does not depend on the thread count. HDF5 files carry object times, so the comparison uses
   the plain text recorders.
9. **A beam with true torsion: `EB31OS`** (added 2026-12-24). The rigid torsion of B31 matters
   more than item 3 says. A beam that carries a slab or another beam on one side turns with it; a
   B31 does not, so it holds the slab as if built in. In the house of `models/house.sp`, by the
   formulas of suanPan's elements:

   | | separate calculation | `EB31OS` | B31 |
   | --- | --- | --- | --- |
   | largest settlement, mm | 11.70 | 11.64 | 10.73 |
   | most loaded pile, kN | 119.4 | 119.4 | 115.0 |
   | largest moment of a beam, kN*m | 61.9 | 60.5 | 55.9 |
   | slab `slb-6` over a support, along Y, kN*m per m, at one place | 7.94 | 8.50 | 4.05 |
   | slab `slb-5` over a support, along X, at one place | 6.68 | 6.98 | 4.08 |

   Reinforcement chosen by the last column would be too weak, so B31 stays only where torsion does
   not matter: in the stiff arms of the pile caps.

   `element EB31OS T i j E G A IZ IY J IW O` is a linear beam with a seventh freedom per node,
   warping. What its source says, and what the probe tries:

   - The orientation is `B3DOSL`. It takes its direction matrix from `B3DL`, so the symmetric rule
     of item 3 holds for it as well. IZ goes with the deflection along local y, IY along local z.
   - `Element BEAMS` gives nine numbers: N; Mz at the first and the second node; My at both; torsion
     at both; warping at both. Those of the first node act on the element from its support side,
     those of the second from beyond it. Loads between the nodes are not in them.
   - With `IW = 0` and free warping the twist is T*L/(G*J). `fix ... E` leaves warping free. All
     bars of a node share the seventh freedom, which makes the elements at a joint stiffer in
     torsion, each by up to 1/8 per joint.
   - Its first six freedoms are those of S4 and B31, so they can share nodes.
   - `Element S` of S4 gives 48 numbers: 2 x 2 points in its plane, at each three points through
     the thickness (at -0.7746, 0 and +0.7746 of half of it), at each s11, s22, s33 and s12; s33
     is zero. A positive moment of the plate stretches its top.

   The numbers of the table and of `models/house.expected.tsv` come from the formulas of
   `EB31OS.cpp`, `S4.cpp`, `B31.cpp` and `Joint.cpp`, written again apart from suanPan; for the beam
   they give the numbers its author left in `Example/Element/EB31OS.supan` to all five digits. The
   separate calculation has the same mesh, plates of another kind and bars of beam theory; its
   settlements agree with OpenSees within 0.1%.

   suanPan itself gives the same (CI, x86_64 and aarch64, 2026-12-23): the cantilevers to 1e-12
   of the theory; the grid as foreseen, the torsion 1.2% above it for the shared warping freedom;
   of the whole house the settlements, the forces of the piles and the ends of all bars within 5e-8
   of the formulas, the six frequencies to all digits shown. Against the separate calculation:
   settlements 0.5%, piles 0.05%, bars 2.7%. The house takes 0.7 to 1 s, its frequencies 3 to
   4.5 s. The first run read the moments of the slabs wrongly, three numbers a point instead of
   four; the rows it kept are right.
10. **A plate that holds on piles: `SGCMS`** (PR 4.5, 2026-12-24; by the formulas of the sources
   and in CI, not in this probe). `S4` takes the shear of a plate at one point, so besides the
   three ways a rigid plate can move it has two more shapes that cost nothing. Under a slab on
   beams nothing wakes them. Under a raft on piles they wake: in `tests/fixtures/house-b` the
   forces of the piles come out 7% apart from the analysis of the program at 300 mm rectangles and
   51% at 150 mm, while that analysis itself stays (134.87 and 134.90 kN in the most loaded pile).

   `element SGCMS T i j k l M t` is a thin plate (`DKT4`) with a membrane whose joints also turn
   about the vertical (`SGCMQ`). Only a rigid plate moves for nothing in it. With `SGCMS` the piles
   of the same raft are 0.04% apart, over 43 houses at most 0.08%, and the moments of slabs come
   closer as well (at most 7.9% of the largest one, where S4 is 22% off in the house of item 9).
   `Element S` gives 60 numbers: five points, the middle of the plate first, at each three through
   the thickness as in S4.

   The formulas, written again apart from suanPan, give the displacement its author left in
   `Example/Element/DKT4.supan` to all five digits. Those he left in `SGCMQ.supan` and
   `SGCMS.supan` belong to an earlier version of the element with 11 shapes of stress in the
   membrane: with 11 the formulas give them, with the 12 of the commit used here other ones
   (0.68553 against 0.69243). A house under its own weight and its people feels nothing of it: its
   membranes are almost idle.

## Runs

| where | report |
| --- | --- |
| tablet (aarch64, PRoot, glibc 2.39, rustc 1.99.0) | `out/run.aarch64.md` |
| CI x86_64, CI aarch64 | branch `ci-evidence`, folder `suanpan/main` |

## Decisions

1. **How suanPan reaches the tablet:** the CI build of the commit in `third_party/suanpan.rev`
   (suanPan 4.4, `01880e6`; `bf64343` before 2026-12-10), for statics and for frequencies alike.
   `tools/suanpan-fetch.sh` takes the archive of the prerelease `suanpan-<first 7 characters>`,
   checks it against `third_party/suanpan.sha256` and unpacks it into `~/.sikkatu/suanpan`; it
   would run from anywhere (`RPATH=$ORIGIN`, glibc symbols up to 2.38). The release from suanPan's own site is not used:
   4.3 has neither `ModalRecorder` nor `ModalForceRecorder`, and its RUNPATH makes it run only
   through its wrapper. suanPan is updated as new versions come out: a new
   `third_party/suanpan.rev`; CI builds and publishes it once; `pin.sh` writes its sha256 to
   `third_party/suanpan.sha256`; the probe passes in CI and on the tablet before anything else
   uses it.
2. **How sikkatu runs it** (`sikkatu-ops/src/second.rs`): `suanPan -nu -nc -f model.sp` in a
   folder of its own, which is its `HOME` as well (it keeps a history there), without `-np`, and every model ends with `analyze ignore-warning`. A run has failed when suanPan exits
   non-zero or on a signal, when its output has an `[ERROR]` line, or when a recorder file is
   missing.
   Warnings go to the run's log.
3. **Environment:** none. No thread variables; the output is identical in every mode, and no
   mode is faster at these sizes.
4. **Spring element:** `Joint`, one `Elastic1D` per direction, global axes. Every node that only
   Joints touch gets a zero mass `mass tag node 0 1 2 3`.
5. **Rigid link of a separate pile cap:** stiff B31 from the cap node to the pile heads, in
   statics and in frequency steps alike (one scheme for both): stiffness at least 1e4 times that
   of the pile springs, density 0, the weight and mass of the cap on its node (ref-09-stiff,
   ref-09-stiff-modal). `mpc` is not used: it is exact in statics, but needs a non-symmetric
   solver and a stiffness that is not singular without the links, and it crashes a frequency
   step.
6. **Column and raft:** the column and the plate share the node. The plate is an `SGCMS` (item 10),
   not an `S4`. Its columns keep it from turning about the vertical, so no node holds UR3.
7. **Element axes:** every B31 takes its orientation vector from the symmetric rule above, so
   suanPan's transposition error does not matter. S[1] is Mz and S[2] is My in local axes, signs
   as in the table; shear from the slope of the moments or from RF; torsion is not read from B31.
8. **Uniform loads on members:** a member under `lineudl3d` is divided into at least 16 B31
   (deflection 0.31% low, nodal moments exact); other members into at least 4.
9. **Beams and columns** (item 9, 2026-12-24; instead of the B31 of decisions 6, 7 and 8):
   `EB31OS`, `IW = 0`, warping left free everywhere, its orientation from the symmetric rule. B31
   stays for the stiff arms of the pile caps. The house is calculated by `sikkatu-solve` itself,
   which needs no other program; suanPan is the second, independent calculation where it can run:
   in CI and in Operit (PR 4.5: `sikkatu-solve/src/deck.rs` writes the model, `solve.run` runs
   it). Slabs and rafts are `SGCMS` (item 10). The matrix is kept by half its band
   (`set symm_mat true`, `set band_mat true`): a house of 33 000 unknowns takes a quarter of a
   gigabyte instead of three quarters.
10. **HDF5:** `hdf5-pure` 0.48.0, no C library. Frequencies come from `R{T}-Modal.h5`; the check
   against `Eigenvalue.h5` must give no difference, the log only its 5 digits.

## For suanPan upstream (not reported yet)

- `B3DL` applies its direction matrix untransposed: wrong axes unless the matrix is symmetric
  (the axes table of item 3 shows it).
- `mpc` in a frequency step crashes (signal 11).
- `Script/linux-patcher.sh` loses `$ORIGIN` in double quotes, so the release RUNPATH is
  `/../lib`.
- A step that stops on an error leaves the exit code 0.
