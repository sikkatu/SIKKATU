# S-SUANPAN: suanPan on the tablet

Probe: `spikes/suanpan` (outside the workspace). Run on the tablet, one command:

```text
bash spikes/suanpan/run.sh
```

It fetches the official 4.3 release for the architecture (sha256 checked) and the build of commit
`bf64343` from the prerelease `suanpan-bf64343` of this repository, prints version, size and `ldd`
of both, runs every model on both and writes `out/run.<arch>.md`. `SUANPAN_43=DIR` and
`SUANPAN_DEV=DIR` use folders already on the machine. Nothing is done by hand.

CI:

- `ci.yml`, job `spike-suanpan`: the probe's own tests (hand numbers, recorder and log parsing, HDF5
  fixtures) with `hdf5-pure` and with `hdf5-metno`.
- `suanpan.yml`: builds suanPan `bf64343` on `ubuntu-24.04` (x86_64) and `ubuntu-24.04-arm`
  (aarch64), glibc 2.39 on both, as on the tablet. `bundle.sh` puts every shared library except
  the C library next to the binary with `RPATH=$ORIGIN`. The probe runs on both runners against 4.3
  and this build (reports in the run's artifacts). The archives, their sha256 and the source of the
  build (GPL-3.0) go to the prerelease `suanpan-bf64343`.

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
| `models/raft-column.sp` | B31 column on an S4 plate on four corner springs | 141.667 / 108.333 kN |
| `models/ref-11.sp` | cantilever with a point mass; Modal, ModalForce, Eigen recorders | 6.892; 11.486; 137.83 Hz; 100% masses |
| `models/ref-12.sp` | two-storey shear frame, floors tied by `mpc` | 5.246; 13.734 Hz; 6.155 / 1.453; 37.889 / 2.111 t (finding: see item 5) |
| `models/ref-12-truss.sp` | the same, floors tied by a stiff `T3D2` | the same |
| `models/ref-12-single.sp` | the same with one 800 x 400 column, no link | the same |

The probe writes the rest itself: the 12 runs of the sign table and the 6 of the axes table
(item 3), and the Spring01/Spring02 attempts (item 4).

Rules every model follows, from the sources:

- `analyze` alone refuses to run after any warning or error (`Toolbox/command.cpp`). The models
  use `analyze ignore-warning`: errors still stop it, and the warnings stay in the log.
- `-np` hides every warning and error, not only progress output. The probe runs with `-nu -nc` and
  reads the log. Once, for ref-01 and ref-02, it checks that `-nu -nc -np` writes the same recorder
  files.
- A `Joint` gives its nodes no DOF labels. On a node that only Joints touch, `fix`, `cload` and
  `mpc` find nothing, so the system is singular or unloaded. Such a node gets a zero mass
  (`mass tag node 0 1 2 3`), which labels U1, U2, U3. The test
  `every_joint_node_has_labelled_dofs` guards it.
- Every B31 uses an orientation vector that keeps the B3DL direction matrix symmetric: 0 0 1 for
  members along X, 1 0 0 for members along Z (see item 3). The test
  `every_b31_has_a_symmetric_b3dl_matrix` guards it.

## What the sources already say (commit `bf64343`; the same parts in 4.3)

To be confirmed by the runs; each item names the check that does it.

1. **Release 4.3.** `suanPan-linux-arm64-openblas.tar.gz` needs glibc symbols up to `GLIBC_2.39`
   (`readelf -V` of the binary and of `lib/`, 2026-12-10): the tablet has 2.39. Its RUNPATH is
   `/../lib`, not `$ORIGIN/../lib`: suanPan's `Script/linux-patcher.sh` calls
   `patchelf --set-rpath "$ORIGIN/../lib"` in double quotes, so the shell drops `$ORIGIN`. The
   binary therefore runs only through `suanPan.sh`, which sets `LD_LIBRARY_PATH`. `bundle.sh`
   quotes it correctly. suanPan's `CHANGELOG.md` lists `ModalRecorder` and `ModalForceRecorder`
   under version 4.4, not 4.3.1. Commit `bf64343` ("Add MKL guard", 2026-11-25) comes after both
   (2026-11-11 and 2026-11-12).
2. **Uniform load.** `lineudl3d` lumps q*le/2 of every segment on its two nodes, without moments.
   The mid-span deflection is then 1 - 0.8/n^2 of the exact one: 5% low with 4 sub-elements and
   0.31% low with 16. The nodal moments stay exact. Consistent nodal loads (the end moments
   +-q*le^2/12) give exact nodal deflections for any n. The B31 section moments, though, then
   come from nodal displacements only, so they differ from the true ones by q*le^2/12.
3. **B31 output.** `Element S` gives, for each of the 6 Lobatto points from node i to node j,
   the section resistance `[N, M1, M2]`:
   - `M1` is minus the sum of sigma*y*A (about local z);
   - `M2` is the sum of sigma*z*A (about local y);
   - there is no shear and no torsion.

   Axes (`B3DL`): x runs from node i to node j, y = normalise(v x x), z = x x y. So the vector `v`
   of `orientation B3DL tag vx vy vz` becomes the local z axis when it is normal to the element.
   `B3DL.cpp` builds the direction matrix with these axes as columns, then applies the matrix
   itself to global vectors (`to_local_vec`) where its transpose is due. That is right only
   when the matrix is symmetric:
   - members along X with `0 0 1`: symmetric;
   - members along Z with `1 0 0`: symmetric;
   - members along Y with `0 0 1`: not symmetric;
   - members along Z with `0 1 0`: not symmetric (an axial load would meet bending stiffness).

   The axes table runs these four cases against L/(E*A) and L^3/(3*E*I). If it confirms the
   problem, it goes to suanPan upstream, and `sikkatu-solve` has to choose its orientation
   vectors (or member element) with it in mind.

   B31 sets its torsional stiffness to 1e3 times its largest bending or axial term, so torsion is
   not physical. The probe measures the twist against T*L/(G*J).
4. **Springs.** `Spring01` and `Spring02` are two-node, two-DOF (U1, U2) axial springs along the
   line of their nodes (`Spring02` takes a strain-stress material). Neither is a three-direction
   spring. `Joint` is: one `Elastic1D` per degree of freedom, in global axes, zero length allowed.
5. **Rigid link.** suanPan has no rigid-body constraint. `mpc` writes linear rows
   sum(weight*u) = 0 with Lagrange multipliers, so u_head = u_node + theta x r for every pile head
   (`ref-09.sp`, with `set symm_mat false` as in suanPan's own example). Two limits:
   - **Static step.** The Newton solver first solves with the stiffness alone, then adds the
     multipliers (`Solver/Newton.cpp`). So the stiffness without the links must not be singular.
     In `ref-09` a very soft B31 (E = 0.01 MPa) hangs the rigid node from a fixed point; it moves
     the answers by about 4e-6 of them.
   - **Frequency step.** Arnoldi passes only K and M to the eigensolver (`Solver/Arnoldi.cpp`).
     An `mpc` is therefore dropped, and `ref-12` should show 5.246 Hz twice. `ref-12-truss` ties
     the floors with stiff `T3D2` bars instead (E*A/L = 1e4 times the storey stiffness).

   `FixedLength3D` (`R3D2`) keeps only a distance.

   **Column and raft:** S4 has six DOFs per node (membrane with drilling UR3, plate UR1 and UR2),
   like B31, so a shared node carries the column moment into the plate. The drilling rotation has
   no stiffness when all nodes turn alike, so the raft holds UR3 of one node.
6. **HDF5.** Every dataset is native double, shape `[n, 1]`, with default properties:
   - `R{T}-Modal.h5`: `Frequency`; one group per direction (`ParticipationFactor`,
     `EffectiveMass`); `Mode i/N{node}`;
   - `R{T}-ModalForce.h5`: `Mode i/Nodes/N{node}` and `Mode i/Elements/E{element}`;
   - `Eigenvalue.h5` (fixed name).

   `hdf5-pure` 0.48.0 reads fixtures written by libhdf5 1.10 with the same calls value for value,
   like `hdf5-metno` 0.15.3 (`tests/fixtures`). `peek eigenvalue` prints Armadillo's default
   format: 4 or 5 significant digits, not 6. The probe records the digits printed and compares the
   frequencies to six digits with `Eigenvalue.h5`.

   In 4.3, `ModalForce` is an unknown recorder. That is an error, and `analyze` then does not run.
   So for 4.3 the probe drops the `Modal` and `ModalForce` lines and takes the frequencies from
   `Eigenvalue.h5`.
7. **ModalForceRecorder.** K*phi assembled per node and K_e*phi_e per element (global axes, 12
   values for a B31). The probe checks K*phi = omega^2*m*phi at the mass node of `ref-11`.
8. **Threads.** suanPan runs elements on TBB (no environment variable), BLAS on OpenBLAS and
   OpenMP. `set num_threads` changes only SuperLU-MT. Assembly goes by graph colours, so the order
   of the sums does not depend on the thread count. HDF5 files carry object times by default, so
   the byte comparison uses the plain text recorders. The probe runs `ref-02`, `ref-05` and
   `raft-column` twice in each of four modes:
   - default;
   - `OMP_NUM_THREADS`, `OPENBLAS_NUM_THREADS`, `MKL_NUM_THREADS` = 1;
   - the same plus `set num_threads 1`;
   - the same plus `taskset -c 0`.

## Runs

| where | rustc | report |
| --- | --- | --- |
| tablet (aarch64, PRoot) | - | `out/run.aarch64.md` (to be committed after the run) |
| CI x86_64, CI aarch64 | toolchain file | artifacts `suanpan-amd64`, `suanpan-arm64` of the workflow `suanpan` |

## Decisions

Open until the tablet run:

- how suanPan reaches the tablet: the 4.3 release (statics), the `bf64343` build (modal);
- the spring element;
- the rigid link and the column-raft node;
- how HDF5 is read;
- the environment `sikkatu-solve` starts the solver with.

The source reading above points to:

- `Joint` with labelled nodes;
- `mpc` for statics and a stiff element (or the single column) for frequencies;
- a shared node;
- `hdf5-pure`.
