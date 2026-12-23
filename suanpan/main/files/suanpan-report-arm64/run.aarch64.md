# S-SUANPAN run on aarch64

- Linux 7.0.0-1020-azure aarch64
- C library: glibc 2.39
- rustc 1.99.0 (b940084d7 2026-09-28)
- CPUs: 4

## 1. Installations

### 4.3: `/home/runner/.cache/sikkatu/suanpan/4.3-aarch64`

- size of the folder: 60M; binary: 44864185 bytes
- RUNPATH: `/../lib`
- newest glibc symbol version needed: GLIBC_2.39
- `suanPan -v`:

```
Copyright (C) 2017-2026 Theodore Chang

This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU General Public License for more details.

You should have received a copy of the GNU General Public License along with this program.  If not, see <https://www.gnu.org/licenses/>.


suanPan is an open source FEM framework.
    The binary (4.3.0) is compiled on Nov  9 2026 with the SSE instruction set.
    The source code of suanPan is hosted on GitHub. https://github.com/TLCFEM/suanPan/
    The documentation is hosted on GitHub. https://suanpan.tlcfem.top/
    The linear algebra support is provided by Armadillo (15.6.2 (Medium Roast Cortado)) with OpenBLAS. https://arma.sourceforge.net/
    The 64-bit indexing is used in Armadillo with local static stack array.
    The shared-memory parallelism support is implemented via TBB (12200) library. https://github.com/oneapi-src/oneTBB/


[From Wikipedia] Deneb is a blue supergiant star in the constellation of Cygnus. It is the brightest star in the constellation and the 19th brightest in the night sky, with an apparent magnitude slightly varying between +1.21 and +1.29. Deneb is one of the vertices of the asterism known as the Summer Triangle and the "head" of the Northern Cross.
```

- ldd with LD_LIBRARY_PATH=lib (as `suanPan.sh` runs it): 0 not found
- ldd of the bare binary: 1 not found

```
	linux-vdso.so.1 (0x0000ff866598b000)
	libtbb.so.12 => not found
	libgomp.so.1 => /lib/aarch64-linux-gnu/libgomp.so.1 (0x0000ff8662df0000)
	libgfortran.so.5 => /lib/aarch64-linux-gnu/libgfortran.so.5 (0x0000ff8662c40000)
	libstdc++.so.6 => /lib/aarch64-linux-gnu/libstdc++.so.6 (0x0000ff86629b0000)
	libm.so.6 => /lib/aarch64-linux-gnu/libm.so.6 (0x0000ff8662900000)
	libgcc_s.so.1 => /lib/aarch64-linux-gnu/libgcc_s.so.1 (0x0000ff86628c0000)
	libc.so.6 => /lib/aarch64-linux-gnu/libc.so.6 (0x0000ff8662700000)
	/lib/ld-linux-aarch64.so.1 (0x0000ff8665940000)
```

### 01880e6: `/home/runner/work/_temp/suanPan-01880e6-linux-arm64`

- size of the folder: 49M; binary: 45415833 bytes
- sha256 of the archive: `5bbb34475fb2f05abd9328d77227d10cecc34a34c83f5ba28e227203e11e7f9d`, the same as in third_party/suanpan.sha256
- build: suanPan commit 01880e669888c66078920454fb3fa5f8597e5bfd;runner ubuntu-24.04-arm, ldd (Ubuntu GLIBC 2.39-0ubuntu8.12) 2.39;build seconds 682;
- RUNPATH: `$ORIGIN`
- newest glibc symbol version needed: GLIBC_2.38
- `suanPan -v`:

```
Copyright (C) 2017-2026 Theodore Chang

This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU General Public License for more details.

You should have received a copy of the GNU General Public License along with this program.  If not, see <https://www.gnu.org/licenses/>.


suanPan is an open source FEM framework.
    The binary (4.4.0) is compiled on Dec 10 2026 with the SSE instruction set.
    The source code of suanPan is hosted on GitHub. https://github.com/TLCFEM/suanPan/
    The documentation is hosted on GitHub. https://suanpan.tlcfem.top/
    The linear algebra support is provided by Armadillo (15.8.0 (Medium Roast Chill)) with OpenBLAS. https://arma.sourceforge.net/
    The 64-bit indexing is used in Armadillo with local static stack array.
    The shared-memory parallelism support is implemented via TBB (12200) library. https://github.com/oneapi-src/oneTBB/


[From Wikipedia] Deneb is a blue supergiant star in the constellation of Cygnus. It is the brightest star in the constellation and the 19th brightest in the night sky, with an apparent magnitude slightly varying between +1.21 and +1.29. Deneb is one of the vertices of the asterism known as the Summer Triangle and the "head" of the Northern Cross.
```

- ldd of the bare binary: 0 not found

```
	linux-vdso.so.1 (0x0000ff774ed8f000)
	libtbb.so.12 => /home/runner/work/_temp/suanPan-01880e6-linux-arm64/libtbb.so.12 (0x0000ff774c160000)
	libgomp.so.1 => /home/runner/work/_temp/suanPan-01880e6-linux-arm64/libgomp.so.1 (0x0000ff774c0d0000)
	libgfortran.so.5 => /home/runner/work/_temp/suanPan-01880e6-linux-arm64/libgfortran.so.5 (0x0000ff774bf10000)
	libstdc++.so.6 => /home/runner/work/_temp/suanPan-01880e6-linux-arm64/libstdc++.so.6 (0x0000ff774bc20000)
	libm.so.6 => /lib/aarch64-linux-gnu/libm.so.6 (0x0000ff774bb70000)
	libgcc_s.so.1 => /home/runner/work/_temp/suanPan-01880e6-linux-arm64/libgcc_s.so.1 (0x0000ff774bb20000)
	libc.so.6 => /lib/aarch64-linux-gnu/libc.so.6 (0x0000ff774b960000)
	/lib/ld-linux-aarch64.so.1 (0x0000ff774ed40000)
```

Probe built without `--features metno` (no libhdf5 here): HDF5 read by hdf5-pure only.

# suanPan `4.3`: `/home/runner/.cache/sikkatu/suanpan/4.3-aarch64/suanPan.sh`

## 2. ref-01 and ref-02 against hand formulas (plus ref-05)

- `ref-01`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-log`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-np`: exit 0, 0.33 s
- `ref-02-log`: exit 0, 0.32 s
- `ref-02-np`: exit 0, 0.32 s
- `ref-02`: exit 0, 0.33 s
- `ref-02-n4`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-02-cons`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-05`: exit 0, 0.32 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-01 tip deflection, mm (-U3 of node 5) | 0.960000 | 0.960000 | +0.000% | 0.500% | pass |
| ref-01 reaction, N (RF3 of node 1) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 0 mm, N*mm (S[2]) | 3.00000e7 | 3.00000e7 | +0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 750 mm, N*mm (S[2]) | 2.25000e7 | 2.25000e7 | -0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 1500 mm, N*mm (S[2]) | 1.50000e7 | 1.50000e7 | +0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 2250 mm, N*mm (S[2]) | 7500000 | 7500000 | +0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 3000 mm, N*mm (S[2]) | 0 | 0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 1, N (B31 records no shear) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 2, N (B31 records no shear) | 10000.00 | 10000.0 | -0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 3, N (B31 records no shear) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 4, N (B31 records no shear) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01: `-nu -nc -np` gives the same recorder files as `-nu -nc` (identical) | 0 | 0 | +0.000% | 0.000% | pass |
| ref-02: `-nu -nc -np` gives the same recorder files as `-nu -nc` (identical) | 0 | 0 | +0.000% | 0.000% | pass |
| ref-02 mid-span deflection, mm (-U3 of node 9) | 1.79438 | 1.80000 | -0.312% | 0.500% | pass |
| ref-02 reaction at node 1, N (RF3 minus the load at the node) (RF3 itself 28125.0) | 30000.0 | 30000.0 | +0.000% | 0.500% | pass |
| ref-02 reaction at node 17, N (RF3 minus the load at the node) (RF3 itself 28125.0) | 30000.0 | 30000.0 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 0 mm, N*mm (S[2]) | 0 | 0 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 1500 mm, N*mm (S[2]) | 3.37500e7 | 3.37500e7 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 3000 mm, N*mm (S[2]) | 4.50000e7 | 4.50000e7 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 4500 mm, N*mm (S[2]) | 3.37500e7 | 3.37500e7 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 6000 mm, N*mm (S[2]) | 0 | 0 | +0.000% | 0.500% | pass |
| ref-02-n4 mid-span deflection, mm (lineudl3d, 4 sub-elements) (lumping alone predicts 1.71000) | 1.71000 | 1.80000 | -5.000% | 0.500% | differs (finding) |
| ref-02-n4 \|M\| at mid-span, N*mm (S[2] of element 2 at node 3) | 4.50000e7 | 4.50000e7 | -0.000% | 0.500% | pass |
| ref-02-cons mid-span deflection, mm (consistent nodal loads, 4 sub-elements) | 1.80000 | 1.80000 | -0.000% | 0.500% | pass |
| ref-02-cons \|M\| at mid-span, N*mm (S[2] of element 2 at node 3) | 4.68750e7 | 4.50000e7 | +4.167% | 0.500% | differs (finding) |
| ref-05 sway, mm (U1 of node 5) | 0.554719 | 0.547073 | +1.398% | 2.000% | pass |
| ref-05 \|M\| left base, N*mm (S[2]) | 1.79741e7 | 1.77806e7 | +1.089% | 2.000% | pass |
| ref-05 \|M\| right base, N*mm (S[2]) | 1.76165e7 | 1.77806e7 | -0.923% | 2.000% | pass |
| ref-05 \|M\| left column at the beam, N*mm (S[2]) | 1.22803e7 | 1.22194e7 | +0.498% | 2.000% | pass |
| ref-05 \|M\| right column at the beam, N*mm (S[2]) | 1.21291e7 | 1.22194e7 | -0.739% | 2.000% | pass |
| ref-05 \|horizontal reaction\| at node 1, N | 10084.8 | 10000.0 | +0.848% | 2.000% | pass |
| ref-05 \|horizontal reaction\| at node 6, N | 9915.20 | 10000.0 | -0.848% | 2.000% | pass |

## 3. B31 `Element S` components, signs and axes (cantilever along +X, local z = global Z)

Each load at the tip node, + and -. `S` at x = 0 (first point of element 1) divided by the statics value at the support (Fx; Fy*L; Fz*L; the moment itself). RF = support force at node 1.

- `sign-+Fx`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fx`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Fy`: exit 0, 0.34 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fy`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Fz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Mx`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Mx`: exit 0, 0.31 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+My`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--My`: exit 0, 0.34 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Mz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Mz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| load at the tip | S at x = 0: S[0], S[1], S[2] | RF of node 1 (U1..UR3) | U of node 5 (U1..UR3) |
| --- | --- | --- | --- |
| +Fx | 10000.0, -4.63842e-11, -1.33475e-11 | -10000.0, 0, 2.15412e-30, 0, 1.33475e-11, 4.63842e-11 | 0.00666667, 3.10827e-18, 7.12077e-19, 0, -4.74718e-22, 2.07218e-21 |
| -Fx | -10000.0, 4.63842e-11, 1.33475e-11 | 10000.0, 0, -2.15412e-30, 0, -1.33475e-11, -4.63842e-11 | -0.00666667, -3.10827e-18, -7.12077e-19, 0, 4.74718e-22, -2.07218e-21 |
| +Fy | -1.79625e-11, 3.00000e7, 3.52429e-10 | -1.32786e-11, -10000.0, 7.97086e-13, 0, -2.26518e-10, -3.00000e7 | 3.10827e-18, 2.66667, -1.90972e-17, 0, 9.54861e-21, 0.00133333 |
| -Fy | 1.79625e-11, -3.00000e7, -3.52429e-10 | 1.32786e-11, 10000.0, -7.97086e-13, 0, 2.26518e-10, 3.00000e7 | -3.10827e-18, -2.66667, 1.90972e-17, 0, -9.54861e-21, -0.00133333 |
| +Fz | 1.76215e-12, 1.38243e-10, -3.00000e7 | -7.34509e-13, 5.46535e-13, -10000.0, 0, 3.00000e7, 2.29513e-10 | 7.12077e-19, -1.90972e-17, 0.960000, 0, -4.80000e-4, -9.54861e-21 |
| -Fz | -1.76215e-12, -1.38243e-10, 3.00000e7 | 7.34509e-13, -5.46535e-13, 10000.0, 0, -3.00000e7, -2.29513e-10 | -7.12077e-19, 1.90972e-17, -0.960000, 0, 4.80000e-4, 9.54861e-21 |
| +Mx | 0, 0, 0 | 0, 0, 0, -1000000, 0, 0 | 0, 0, 0, 8.00000e-9, 0, 0 |
| -Mx | 0, 0, 0 | 0, 0, 0, 1000000, 0, 0 | 0, 0, 0, -8.00000e-9, 0, 0 |
| +My | -4.26326e-13, -1.45519e-11, 1.00000e7 | 6.16636e-13, 6.67223e-14, 9.92542e-8, 0, -1.00000e7, -2.61382e-11 | -4.74718e-19, 9.54861e-18, -0.480000, 0, 3.20000e-4, 6.36574e-21 |
| -My | 4.26326e-13, 1.45519e-11, -1.00000e7 | -6.16636e-13, -6.67223e-14, -9.92542e-8, 0, 1.00000e7, 2.61382e-11 | 4.74718e-19, -9.54861e-18, 0.480000, 0, -3.20000e-4, -6.36574e-21 |
| +Mz | 8.81073e-13, 1.00000e7, -1.98384e-11 | 1.22499e-12, -3.64532e-8, -3.30611e-13, 0, 1.50280e-10, -1.00000e7 | 2.07218e-18, 1.33333, -9.54861e-18, 0, 6.36574e-21, 8.88889e-4 |
| -Mz | -8.81073e-13, -1.00000e7, 1.98384e-11 | -1.22499e-12, 3.64532e-8, 3.30611e-13, 0, -1.50280e-10, 1.00000e7 | -2.07218e-18, -1.33333, 9.54861e-18, 0, -6.36574e-21, -8.88889e-4 |

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| Fx: S[0] / statics, + load (sign +1) | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| Fx: S[0] flips with the load (ratio + minus ratio -) | 0 | 0 | +0.000% | 0.000% | pass |
| Fy: S[1] / statics, + load (sign +1) | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| Fy: S[1] flips with the load (ratio + minus ratio -) | 0 | 0 | +0.000% | 0.000% | pass |
| Fz: S[2] / statics, + load (sign -1) | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| Fz: S[2] flips with the load (ratio + minus ratio -) | 0 | 0 | +0.000% | 0.000% | pass |
| Mx: tip twist UR1 against T*L/(G*J), G = E/2.4, J of 300 x 500 (B31 sets its torsion stiffness to 1e3 times its largest bending/axial term) | -8.00000e-9 | 8.51858e-5 | -100.009% | 0.500% | differs (finding) |
| My: S[2] / statics, + load (sign +1) | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| My: S[2] flips with the load (ratio + minus ratio -) | 0 | 0 | +0.000% | 0.000% | pass |
| Mz: S[1] / statics, + load (sign +1) | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| Mz: S[1] flips with the load (ratio + minus ratio -) | 0 | 0 | +0.000% | 0.000% | pass |

Axes: cantilevers of section B, 10 kN at the tip, against beam theory in the member's own local axes; relative error of the tip displacement and of the tip rotation (vectors). Symmetric: the B3DL direction matrix is symmetric for that member and vector.

- `axes-pXv001sFz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pXv010nFz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pYv00m1sFz`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pYv001nFz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv100sFx`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv100sFz`: exit 0, 0.34 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv010nFy`: exit 0, 0.34 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv010nFz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-122v21m2sFz`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-122v001nFz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-05-xz`: exit 0, 0.33 s
- `frame-yz-sym`: exit 0, 0.32 s
- `frame-yz-nonsym`: exit 0, 0.32 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| axes +X, v = 0 0 1 (symmetric), Fz: tip displacement, relative error (suanPan 7.12077e-19, -1.90972e-17, 0.960000, 0, -4.80000e-4, -9.54861e-21; theory 0, 0, 0.960000, 0, -4.80000e-4, 0) | 8.91070e-13 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 0 1 (symmetric), Fz: tip rotation, relative error | 5.86034e-13 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 1 0 (not symmetric), Fz: tip displacement, relative error (suanPan 3.10827e-18, 1.90972e-17, 2.66667, 0, -0.00133333, 9.54861e-21; theory 0, 0, 2.66667, 0, -0.00133333, 0) | 3.28237e-13 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 1 0 (not symmetric), Fz: tip rotation, relative error | 2.19388e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 -1 (symmetric), Fz: tip displacement, relative error (suanPan 1.90972e-17, -7.12077e-19, 0.960000, 4.80000e-4, 0, -9.54861e-21; theory 0, 0, 0.960000, 4.80000e-4, 0, 0) | 9.26342e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 -1 (symmetric), Fz: tip rotation, relative error | 6.13026e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 1 (not symmetric), Fz: tip displacement, relative error (suanPan -1.90972e-17, -7.12077e-19, 0.960000, -4.80000e-4, 0, -9.54861e-21; theory 0, 0, 0.960000, 4.80000e-4, 0, 0) | 9.26342e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 1 (not symmetric), Fz: tip rotation, relative error | 2.00000 | 0 | +200.000% | 0.500% | differs (finding) |
| axes +Z, v = 1 0 0 (symmetric), Fx: tip displacement, relative error (suanPan 0.960000, 1.90972e-17, 7.12077e-19, -9.54861e-21, 4.80000e-4, 0; theory 0.960000, 0, 0, 0, 4.80000e-4, 0) | 1.00521e-12 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fx: tip rotation, relative error | 6.83612e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fz: tip displacement, relative error (suanPan 7.12077e-19, -3.10827e-18, 0.00666667, 2.07218e-21, 4.74718e-22, 0; theory 0, 0, 0.00666667, 0, 0, 0) | 4.78319e-16 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fz: tip rotation, relative error | 9.56638e-16 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 0 1 0 (not symmetric), Fy: tip displacement, relative error (suanPan 7.12077e-19, 0.00666667, 3.10827e-18, 2.07218e-21, 0, -4.74718e-22; theory 0, 0.960000, 0, -4.80000e-4, 0, 0) | 0.993056 | 0 | +99.306% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fy: tip rotation, relative error | 1.00000 | 0 | +100.000% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fz: tip displacement, relative error (suanPan -1.90972e-17, 3.10827e-18, 2.66667, 0.00133333, 0, 9.54861e-21; theory 0, 0, 0.00666667, 0, 0, 0) | 399.000 | 0 | +39900.000% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fz: tip rotation, relative error | 600.000 | 0 | +60000.000% | 0.500% | differs (finding) |
| axes 1 2 2, v = 2 1 -2 (symmetric), Fz: tip displacement, relative error (suanPan 0.167407, -0.802963, 0.725926, 5.09630e-4, -6.51852e-5, -1.89630e-4; theory 0.167407, -0.802963, 0.725926, 5.09630e-4, -6.51852e-5, -1.89630e-4) | 1.61511e-11 | 0 | +0.000% | 0.500% | pass |
| axes 1 2 2, v = 2 1 -2 (symmetric), Fz: tip rotation, relative error | 1.62825e-11 | 0 | +0.000% | 0.500% | pass |
| axes 1 2 2, v = 0 0 1 (not symmetric), Fz: tip displacement, relative error (suanPan -0.583697, -0.709333, 1.48207, -7.68545e-4, -1.60000e-4, -3.79259e-4; theory -0.211852, -0.423704, 0.536296, 3.20000e-4, -1.60000e-4, 0) | 1.47526 | 0 | +147.526% | 0.500% | differs (finding) |
| axes 1 2 2, v = 0 0 1 (not symmetric), Fz: tip rotation, relative error | 3.22196 | 0 | +322.196% | 0.500% | differs (finding) |
| frame-yz-sym (beam v = 0 0 -1): sway along Y, mm (ref-05: along X) (against ref-05 in the XZ plane) | 0.554719 | 0.554719 | +0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|M\| at the base y = 0, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.79741e7 | 1.79741e7 | +0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|M\| at the base y = 6000, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.76165e7 | 1.76165e7 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): vertical reaction at the base y = 0, N (RF3) (against ref-05 in the XZ plane) | -4068.23 | -4068.23 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): vertical reaction at the base y = 6000, N (RF3) (against ref-05 in the XZ plane) | 4068.23 | 4068.23 | +0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|N\| of the beam (S[0] of element 9; ref-05: \|horizontal reaction\| at node 6), N (against ref-05 in the XZ plane) | 9915.20 | 9915.20 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): sway along Y, mm (ref-05: along X) (against ref-05 in the XZ plane) | 0.554719 | 0.554719 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): \|M\| at the base y = 0, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.79741e7 | 1.79741e7 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): \|M\| at the base y = 6000, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.76165e7 | 1.76165e7 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): vertical reaction at the base y = 0, N (RF3) (against ref-05 in the XZ plane) | 4068.23 | -4068.23 | +200.000% | 0.001% | differs (finding) |
| frame-yz-nonsym (beam v = 0 0 1): vertical reaction at the base y = 6000, N (RF3) (against ref-05 in the XZ plane) | -4068.23 | 4068.23 | -200.000% | 0.001% | differs (finding) |
| frame-yz-nonsym (beam v = 0 0 1): \|N\| of the beam (S[0] of element 9; ref-05: \|horizontal reaction\| at node 6), N (against ref-05 in the XZ plane) | 9915.20 | 9915.20 | -0.000% | 0.001% | pass |

## 4. Springs: Joint, Spring01, Spring02

- `springs-joint`: exit 0, 0.32 s
- `ref-06`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| Joint, 1000 N along X: displacement, mm | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| Joint, 1000 N along X: other components, mm | 0 | 0 | +0.000% | 0.000% | pass |
| Joint, 1000 N along X: spring force, N (\|S[0]\|) | 1000.00 | 1000.00 | +0.000% | 0.500% | pass |
| Joint, 1000 N along Y: displacement, mm | 0.500000 | 0.500000 | +0.000% | 0.500% | pass |
| Joint, 1000 N along Y: other components, mm | 0 | 0 | +0.000% | 0.000% | pass |
| Joint, 1000 N along Y: spring force, N (\|S[1]\|) | 1000.00 | 1000.00 | +0.000% | 0.500% | pass |
| Joint, 1000 N along Z: displacement, mm | 0.333333 | 0.333333 | +0.000% | 0.500% | pass |
| Joint, 1000 N along Z: other components, mm | 0 | 0 | +0.000% | 0.000% | pass |
| Joint, 1000 N along Z: spring force, N (\|S[2]\|) | 1000.00 | 1000.00 | +0.000% | 0.500% | pass |
| ref-06 settlement of the top, mm (-U3 of node 6) | 4.25000 | 4.25000 | -0.000% | 0.500% | pass |
| ref-06 top displacement along X, mm (U1 of node 6) | 7.62500 | 7.62500 | +0.000% | 0.500% | pass |
| ref-06 spring force along X, N | 40000.0 | 40000.0 | -0.000% | 0.500% | pass |
| ref-06 axial spring force, N | 400000 | 400000 | -0.000% | 0.500% | pass |

Spring01 and Spring02 along X between node 1 (fixed) and node 2, k = 1000, 1000 N on node 2:

- `spring01-x`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring01-y`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. / [ERROR] Newton.cpp:101 ~> Error code 1 received.`
- `spring01-z`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring02-x`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring02-y`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. / [ERROR] Newton.cpp:101 ~> Error code 1 received.`
- `spring02-z`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| element | load along | exit | U of node 2 | log |
| --- | --- | --- | --- | --- |
| Spring01 | X | 0 | 1.00000, 0 | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring01 | Y | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. |
| Spring01 | Z | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring02 | X | 0 | 1000000, 0 | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring02 | Y | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. |
| Spring02 | Z | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |

## 5. Rigid link of a separate pile cap (ref-09: mpc; ref-09-stiff: stiff B31) and a B31 column on an S4 raft

- `ref-09`: exit 0, 0.34 s
- `ref-09-stiff`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `raft-column`: exit 0, 0.33 s

Spring forces (|Fz|, N), Joint 401/404 at x = -1500, 402/403 at x = +1500: 401: 108333; 402: 141667; 403: 141667; 404: 108333

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-09 settlement of the node, mm (-U3) | 1.99999 | 2.00000 | -0.000% | 0.500% | pass |
| ref-09 \|rotation\| of the node, rad (UR1) | 8.88889e-4 | 8.88889e-4 | -0.000% | 0.500% | pass |
| ref-09 node displacement along X, mm (U1) | 0.999997 | 1.00000 | -0.000% | 0.500% | pass |
| ref-09 axial force of pile 11 (y = 750), N | 266666 | 266667 | -0.000% | 0.500% | pass |
| ref-09 horizontal force of pile 11, N | 19999.9 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09 axial force of pile 12 (y = 750), N | 266666 | 266667 | -0.000% | 0.500% | pass |
| ref-09 horizontal force of pile 12, N | 19999.9 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09 axial force of pile 13 (y = -750), N | 133333 | 133333 | -0.001% | 0.500% | pass |
| ref-09 horizontal force of pile 13, N | 19999.9 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09 axial force of pile 14 (y = -750), N | 133333 | 133333 | -0.001% | 0.500% | pass |
| ref-09 horizontal force of pile 14, N | 19999.9 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09 pile 11: \|u - (u_node + theta x r)\|, mm | 5.63447e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 12: \|u - (u_node + theta x r)\|, mm | 1.80996e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 13: \|u - (u_node + theta x r)\|, mm | 3.66753e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 14: \|u - (u_node + theta x r)\|, mm | 3.00657e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09-stiff settlement of the node, mm (-U3) | 2.00012 | 2.00000 | +0.006% | 0.500% | pass |
| ref-09-stiff \|rotation\| of the node, rad (UR1) | 8.88944e-4 | 8.88889e-4 | +0.006% | 0.500% | pass |
| ref-09-stiff node displacement along X, mm (U1) | 1.00001 | 1.00000 | +0.001% | 0.500% | pass |
| ref-09-stiff axial force of pile 11 (y = 750), N | 266667 | 266667 | +0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 11, N | 20000.0 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09-stiff axial force of pile 12 (y = 750), N | 266667 | 266667 | +0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 12, N | 20000.0 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09-stiff axial force of pile 13 (y = -750), N | 133333 | 133333 | -0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 13, N | 20000.0 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09-stiff axial force of pile 14 (y = -750), N | 133333 | 133333 | -0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 14, N | 20000.0 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09-stiff pile 11: \|u - (u_node + theta x r)\|, mm | 1.65728e-4 | 0 | +0.017% | 1.000% | pass |
| ref-09-stiff pile 12: \|u - (u_node + theta x r)\|, mm | 1.65728e-4 | 0 | +0.017% | 1.000% | pass |
| ref-09-stiff pile 13: \|u - (u_node + theta x r)\|, mm | 8.28641e-5 | 0 | +0.008% | 1.000% | pass |
| ref-09-stiff pile 14: \|u - (u_node + theta x r)\|, mm | 8.28641e-5 | 0 | +0.008% | 1.000% | pass |
| raft: spring force on the more loaded side, N (x = +1500) | 141667 | 141667 | -0.000% | 0.500% | pass |
| raft: spring force on the other side, N | 108333 | 108333 | -0.000% | 0.500% | pass |
| raft: sum of the four spring forces, N | 500000 | 500000 | -0.000% | 0.500% | pass |

## 6-7. ModalRecorder, ModalForceRecorder and HDF5 (ref-11, ref-12, ref-09-stiff-modal)

Readers: hdf5-pure 0.48.0.

- 4.3: the `Modal` and `ModalForce` recorder lines are left out of the models
- `ref-11`: exit 0, 0.32 s
  - `ref-11`: no `R1-Modal.h5`
  - `ref-11`: no `R2-ModalForce.h5`
- `ref-12`: exit 139, 4.98 s
  - `ref-12`: no `R1-Modal.h5`
  - `ref-12`: no `R2-ModalForce.h5`
  - `ref-12`: no `Eigenvalue.h5`
- `ref-12-truss`: exit 0, 0.41 s
  - `ref-12-truss`: no `R1-Modal.h5`
  - `ref-12-truss`: no `R2-ModalForce.h5`
- `ref-12-single`: exit 0, 0.32 s
  - `ref-12-single`: no `R1-Modal.h5`
  - `ref-12-single`: no `R2-ModalForce.h5`
- `ref-09-stiff-modal`: exit 0, 0.36 s
  - `ref-09-stiff-modal`: no `R1-Modal.h5`
  - `ref-09-stiff-modal`: no `R2-ModalForce.h5`

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-11 f1 from Eigenvalue.h5, Hz | 6.89161 | 6.89161 | +0.000% | 1.000% | pass |
| ref-11 f2 from Eigenvalue.h5, Hz | 11.4860 | 11.4860 | -0.000% | 1.000% | pass |
| ref-11 f3 from Eigenvalue.h5, Hz | 137.832 | 137.832 | +0.000% | 1.000% | pass |
| ref-12 f1 from log, Hz | none | 5.24604 | - | 1.000% | differs (finding) |
| ref-12 f2 from log, Hz | none | 13.7343 | - | 1.000% | differs (finding) |
| ref-12-truss f1 from Eigenvalue.h5, Hz | 5.24604 | 5.24604 | +0.000% | 1.000% | pass |
| ref-12-truss f2 from Eigenvalue.h5, Hz | 13.7343 | 13.7343 | -0.000% | 1.000% | pass |
| ref-12-single f1 from Eigenvalue.h5, Hz | 5.24604 | 5.24604 | -0.000% | 1.000% | pass |
| ref-12-single f2 from Eigenvalue.h5, Hz | 13.7343 | 13.7343 | -0.000% | 1.000% | pass |
| ref-09-stiff-modal f1 from Eigenvalue.h5, Hz | 14.2352 | 14.2353 | -0.000% | 1.000% | pass |
| ref-09-stiff-modal f2 from Eigenvalue.h5, Hz | 14.2352 | 14.2353 | -0.000% | 1.000% | pass |
| ref-09-stiff-modal f3 from Eigenvalue.h5, Hz | 31.8303 | 31.8310 | -0.002% | 1.000% | pass |

## 8. Repeatability: the same model twice, recorder files compared byte by byte

- `repeat-ref-02-m0-a`: exit 0, 0.33 s
- `repeat-ref-02-m0-b`: exit 0, 0.33 s
- `repeat-ref-02-m1-a`: exit 0, 0.47 s
- `repeat-ref-02-m1-b`: exit 0, 0.48 s
- `repeat-ref-02-m2-a`: exit 0, 0.47 s
- `repeat-ref-02-m2-b`: exit 0, 0.47 s
- `repeat-ref-02-m3-a`: exit 0, 0.49 s
- `repeat-ref-02-m3-b`: exit 0, 0.48 s
- `repeat-ref-05-m0-a`: exit 0, 0.33 s
- `repeat-ref-05-m0-b`: exit 0, 0.32 s
- `repeat-ref-05-m1-a`: exit 0, 0.47 s
- `repeat-ref-05-m1-b`: exit 0, 0.47 s
- `repeat-ref-05-m2-a`: exit 0, 0.47 s
- `repeat-ref-05-m2-b`: exit 0, 0.47 s
- `repeat-ref-05-m3-a`: exit 0, 0.47 s
- `repeat-ref-05-m3-b`: exit 0, 0.47 s
- `repeat-raft-column-m0-a`: exit 0, 0.33 s
- `repeat-raft-column-m0-b`: exit 0, 0.33 s
- `repeat-raft-column-m1-a`: exit 0, 0.48 s
- `repeat-raft-column-m1-b`: exit 0, 0.48 s
- `repeat-raft-column-m2-a`: exit 0, 0.48 s
- `repeat-raft-column-m2-b`: exit 0, 0.48 s
- `repeat-raft-column-m3-a`: exit 0, 0.48 s
- `repeat-raft-column-m3-b`: exit 0, 0.48 s

| model | mode | two runs identical | first differing file | time 1, s | time 2, s | same as default |
| --- | --- | --- | --- | --- | --- | --- |
| ref-02 | default | yes | - | 0.327 | 0.328 | - |
| ref-02 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.473 | 0.475 | yes |
| ref-02 | same + set num_threads 1 | yes | - | 0.473 | 0.472 | yes |
| ref-02 | same + taskset -c 0 | yes | - | 0.493 | 0.477 | yes |
| ref-05 | default | yes | - | 0.329 | 0.321 | - |
| ref-05 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.472 | 0.474 | yes |
| ref-05 | same + set num_threads 1 | yes | - | 0.473 | 0.472 | yes |
| ref-05 | same + taskset -c 0 | yes | - | 0.474 | 0.474 | yes |
| raft-column | default | yes | - | 0.328 | 0.327 | - |
| raft-column | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.478 | 0.478 | yes |
| raft-column | same + set num_threads 1 | yes | - | 0.477 | 0.478 | yes |
| raft-column | same + taskset -c 0 | yes | - | 0.482 | 0.483 | yes |

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-02: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |
| ref-05: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |

## 9. A beam with true torsion: EB31OS alone, in a grid and in a whole house

Cantilevers of section B: 10 kN and a torque of 1 kN*m at the tip. `BEAMS` of the first element: N; Mz at its two ends; My at both; torsion at both; the last two (warping) are not compared.

- `os-pXv001sFz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `os-pYv00m1sFz`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `os-pZv100sFx`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `os-pZv100sFz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `os-122v21m2sFz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| EB31OS +X, v = 0 0 1 (symmetric), Fz: tip displacement, relative error (suanPan 0, 0, 0.960000; theory 0, 0, 0.960000) | 1.52309e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +X, v = 0 0 1 (symmetric), Fz: tip rotation with the twist, relative error (suanPan 8.51858e-5, -4.80000e-4, 0; theory 8.51858e-5, -4.80000e-4, 0) | 1.06447e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +X, v = 0 0 1 (symmetric), Fz: `BEAMS` of element 1, relative error (suanPan 0, 0, 0, 3.00000e7, -2.25000e7, -1000000, 1000000; theory 0, 0, 0, 3.00000e7, -2.25000e7, -1000000, 1000000) | 6.45662e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Y, v = 0 0 -1 (symmetric), Fz: tip displacement, relative error (suanPan 0, 0, 0.960000; theory 0, 0, 0.960000) | 1.46989e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Y, v = 0 0 -1 (symmetric), Fz: tip rotation with the twist, relative error (suanPan 4.80000e-4, 8.51858e-5, 0; theory 4.80000e-4, 8.51858e-5, 0) | 1.03107e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Y, v = 0 0 -1 (symmetric), Fz: `BEAMS` of element 1, relative error (suanPan 0, 0, 0, -3.00000e7, 2.25000e7, -1000000, 1000000; theory 0, 0, 0, -3.00000e7, 2.25000e7, -1000000, 1000000) | 6.30585e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fx: tip displacement, relative error (suanPan 0.960000, 0, 0; theory 0.960000, 0, 0) | 1.46989e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fx: tip rotation with the twist, relative error (suanPan 0, 4.80000e-4, 8.51858e-5; theory 0, 4.80000e-4, 8.51858e-5) | 1.03112e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fx: `BEAMS` of element 1, relative error (suanPan 0, 0, 0, 3.00000e7, -2.25000e7, -1000000, 1000000; theory 0, 0, 0, 3.00000e7, -2.25000e7, -1000000, 1000000) | 6.30584e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fz: tip displacement, relative error (suanPan 0, 0, 0.00666667; theory 0, 0, 0.00666667) | 0 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fz: tip rotation with the twist, relative error (suanPan 0, 0, 8.51858e-5; theory 0, 0, 8.51858e-5) | 1.40002e-14 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fz: `BEAMS` of element 1, relative error (suanPan 10000.0, 0, 0, 0, 0, -1000000, 1000000; theory 10000.0, 0, 0, 0, 0, -1000000, 1000000) | 7.00803e-14 | 0 | +0.000% | 0.000% | pass |
| EB31OS 1 2 2, v = 2 1 -2 (symmetric), Fz: tip displacement, relative error (suanPan 0.167407, -0.802963, 0.725926; theory 0.167407, -0.802963, 0.725926) | 1.56779e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS 1 2 2, v = 2 1 -2 (symmetric), Fz: tip rotation with the twist, relative error (suanPan 5.38025e-4, -8.39465e-6, -1.32839e-4; theory 5.38025e-4, -8.39465e-6, -1.32839e-4) | 1.22075e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS 1 2 2, v = 2 1 -2 (symmetric), Fz: `BEAMS` of element 1, relative error (suanPan 6666.67, -1.00000e7, 7500000, -2.00000e7, 1.50000e7, -1000000, 1000000; theory 6666.67, -1.00000e7, 7500000, -2.00000e7, 1.50000e7, -1000000, 1000000) | 6.44463e-13 | 0 | +0.000% | 0.000% | pass |

Grid: a cross beam on the middle of a main beam, 100 kN where they meet. The torsion of the main beam is what bends the end of the cross beam. All bars of a node share the warping freedom, so the two elements at the joint twist less easily: by 1/72 of the half of the main beam in 8 elements.

- `os-grid`: exit 0, 0.32 s
- `b31-grid`: exit 0, 0.32 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| grid, EB31OS: settlement of the joint, mm (-U3) | 1.10620 | 1.10658 | -0.035% | 0.500% | pass |
| grid, EB31OS: turn of the joint, rad (UR1) | 3.30754e-4 | 3.31860e-4 | -0.333% | 0.500% | pass |
| grid, EB31OS: torsion in the left half of the main beam, N*mm | 3940791 | 3895721 | +1.157% | 2.000% | pass |
| grid, EB31OS: torsion in the right half of the main beam, N*mm | 3940791 | 3895721 | +1.157% | 2.000% | pass |
| grid, EB31OS: moment at the end of the cross beam, N*mm (twice the torsion) | 7881582 | 7791442 | +1.157% | 2.000% | pass |
| grid, B31: turn of the joint, rad (UR1) (the torsion of B31 is rigid) | 1.39309e-7 | 3.31860e-4 | -99.958% | 0.500% | differs (finding) |
| grid, B31: moment at the end of the cross beam, N*mm | 3.48274e7 | 7791442 | +346.995% | 2.000% | differs (finding) |

A whole house (`models/house.sp`): 1134 nodes, 523 bars, 850 plates, 57 piles. The numbers of suanPan stand against the same formulas written again apart from it (the largest difference of a kind over its largest number) and against a separate calculation with other plates and bars.

- `house`: exit 0, 1.04 s
- `house-b31`: exit 0, 1.03 s
- `house-modal`: exit 0, 3.40 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| house, settlements of the slabs, mm: against the formulas | 4.12869e-8 | 0 | +0.000% | 0.001% | pass |
| house, settlements of the slabs, mm: against the separate calculation | 0.00548257 | 0 | +0.548% | 1.000% | pass |
| house, forces of the piles, N: against the formulas | 4.25448e-8 | 0 | +0.000% | 0.001% | pass |
| house, forces of the piles, N: against the separate calculation | 4.57442e-4 | 0 | +0.046% | 1.000% | pass |
| house, end forces of the beams and columns, N and N*mm: against the formulas | 1.05893e-8 | 0 | +0.000% | 0.001% | pass |
| house, end forces of the beams and columns, N and N*mm: against the separate calculation | 0.0268263 | 0 | +2.683% | 3.000% | pass |
| house, moments of the slabs, N*mm per mm: against the formulas | 0.999792 | 0 | +99.979% | 0.001% | **FAIL** |
| house, moments of the slabs, N*mm per mm: against the separate calculation | 0.999792 | 0 | +99.979% | 8.000% | differs (finding) |
| house: the forces of all piles together, N (the loads) | -5664698 | -5664698 | -0.000% | 0.000% | pass |
| house-b31, settlements of the slabs, mm: against the formulas | 4.39858e-9 | 0 | +0.000% | 0.001% | pass |
| house-b31, settlements of the slabs, mm: against the separate calculation | 0.0829163 | 0 | +8.292% | 1.000% | differs (finding) |
| house-b31, forces of the piles, N: against the formulas | 4.01769e-8 | 0 | +0.000% | 0.001% | pass |
| house-b31, forces of the piles, N: against the separate calculation | 0.0452046 | 0 | +4.520% | 1.000% | differs (finding) |
| house-b31, moments of the slabs, N*mm per mm: against the formulas | 1.00444 | 0 | +100.444% | 0.001% | differs (finding) |
| house-b31, moments of the slabs, N*mm per mm: against the separate calculation | 1.00001 | 0 | +100.001% | 8.000% | differs (finding) |
| house, frequency 1, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 1.47566) | 1.47593 | 1.47593 | +0.000% | 0.010% | pass |
| house, frequency 2, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 1.49237) | 1.49243 | 1.49243 | +0.000% | 0.010% | pass |
| house, frequency 3, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 1.65003) | 1.64723 | 1.64723 | -0.000% | 0.010% | pass |
| house, frequency 4, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 3.70355) | 3.72082 | 3.72082 | +0.000% | 0.010% | pass |
| house, frequency 5, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 3.76254) | 3.77214 | 3.77214 | +0.000% | 0.010% | pass |
| house, frequency 6, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 3.83885) | 3.85669 | 3.85669 | -0.000% | 0.010% | pass |

| the house with EB31OS | suanPan | formulas | separate calculation |
| --- | --- | --- | --- |
| lowest point of slb-1 | -9.83415 | -9.83415 | -9.85324 |
| lowest point of slb-2 | -11.6402 | -11.6402 | -11.7014 |
| lowest point of slb-3 | -9.20538 | -9.20538 | -9.22212 |
| lowest point of slb-4 | -10.0822 | -10.0822 | -10.1464 |
| lowest point of slb-5 | -9.02292 | -9.02292 | -9.05937 |
| lowest point of slb-6 | -9.62560 | -9.62560 | -9.62960 |
| lowest point of slb-7 | -8.21557 | -8.21557 | -8.20578 |
| lowest point of slb-8 | -8.72388 | -8.72388 | -8.71888 |
| lowest point of slb-9 | -9.23365 | -9.23365 | -9.23939 |
| lowest point of slb-10 | -8.06657 | -8.06657 | -8.08052 |
| lowest point of slb-11 | -8.69912 | -8.69912 | -8.72991 |
| lowest point of slb-12 | -8.33438 | -8.33438 | -8.37349 |
| lowest point of slb-13 | -9.06776 | -9.06776 | -9.11083 |
| moment of bem-28 | -6.04846e7 | -6.04846e7 | -6.19347e7 |
| moment of bem-24 | -5.94197e7 | -5.94197e7 | -6.06034e7 |
| moment of bem-32 | -5.85592e7 | -5.85592e7 | -5.97157e7 |
| moment of bem-33 | 5.35832e7 | 5.35832e7 | 5.33887e7 |
| moment of bem-15 | 5.14983e7 | 5.14983e7 | 5.22757e7 |
| moment of bem-29 | 5.12584e7 | 5.12584e7 | 5.13234e7 |
| moment of bem-25 | 5.11273e7 | 5.11273e7 | 5.08537e7 |
| moment of bem-34 | -4.42587e7 | -4.42587e7 | -4.51993e7 |
| moment of bem-14 | -4.24448e7 | -4.24448e7 | -4.41063e7 |
| moment of bem-6 | -4.20622e7 | -4.20622e7 | -4.28653e7 |
| moment of bem-13 | 4.11782e7 | 4.11782e7 | 4.17474e7 |
| moment of bem-21 | 3.98567e7 | 3.98567e7 | 3.97530e7 |
| moment of bem-20 | -3.96272e7 | -3.96272e7 | -4.04698e7 |
| moment of bem-17 | 3.87206e7 | 3.87206e7 | 3.88935e7 |
| moment of ftg-31 | -3.63457e7 | -3.63457e7 | -3.64435e7 |
| moment of bem-8 | 3.59556e7 | 3.59556e7 | 3.74668e7 |
| torsion of bem-2 | -6766774 | -6766774 | -6429409 |
| torsion of bem-6 | 6720022 | 6720022 | 6089535 |
| torsion of bem-31 | 6683319 | 6683319 | 6469899 |
| torsion of bem-25 | 6604790 | 6604790 | 5558832 |
| torsion of bem-34 | -6590524 | -6590524 | -6422476 |
| torsion of bem-20 | 6246844 | 6246844 | 6097171 |
| axial force of col-7 | -339528 | -339528 | -339659 |
| axial force of col-8 | -309001 | -309001 | -309074 |
| axial force of col-12 | -301609 | -301609 | -301761 |
| axial force of col-9 | -291442 | -291442 | -291527 |
| over a support, slb-1 along X | 11.9748 | 5262.83 | 5095.18 |
| in the span, slb-1 along X | -7.74229 | -5336.27 | -5373.78 |
| over a support, slb-1 along Y | 4.28199 | 5366.33 | 5217.43 |
| in the span, slb-1 along Y | 16.6012 | -5999.38 | -6028.34 |
| over a support, slb-2 along X | 11.4679 | 8788.13 | 8752.84 |
| in the span, slb-2 along X | 2.77743 | -8101.51 | -8113.00 |
| over a support, slb-2 along Y | 28.0018 | 6190.34 | 5988.53 |
| in the span, slb-2 along Y | -1.87104 | -8994.07 | -9014.27 |
| over a support, slb-3 along X | -9.91538 | 4889.41 | 4846.32 |
| in the span, slb-3 along X | 2.60214 | 263.724 | 337.416 |
| over a support, slb-3 along Y | -17.9678 | 5658.73 | 5560.78 |
| in the span, slb-3 along Y | -30.2157 | -3886.26 | -3869.32 |
| over a support, slb-4 along X | -6.55890 | 5130.23 | 4967.21 |
| in the span, slb-4 along X | -7.34164 | -6900.60 | -6929.12 |
| over a support, slb-4 along Y | -27.6561 | 6043.99 | 5887.58 |
| in the span, slb-4 along Y | 5.54355 | -6599.46 | -6638.73 |
| over a support, slb-5 along X | 112.741 | 6981.58 | 6675.30 |
| in the span, slb-5 along X | 9.06925 | -5201.08 | -5175.39 |
| over a support, slb-5 along Y | 20.3003 | 7580.74 | 7741.25 |
| in the span, slb-5 along Y | -19.9875 | -4699.92 | -4587.33 |
| over a support, slb-6 along X | -78.1778 | 5910.89 | 5882.25 |
| in the span, slb-6 along X | 459.312 | -4299.84 | -4121.39 |
| over a support, slb-6 along Y | -34.4955 | 8500.89 | 7937.09 |
| in the span, slb-6 along Y | 63.8443 | -2103.00 | -1694.68 |
| over a support, slb-7 along X | 20.9630 | 4450.75 | 4423.62 |
| in the span, slb-7 along X | -14.9471 | 1020.10 | 1067.04 |
| over a support, slb-7 along Y | 28.6895 | 6840.02 | 6840.06 |
| in the span, slb-7 along Y | -129.351 | -1463.52 | -1266.09 |
| over a support, slb-8 along X | 122.122 | 5189.81 | 5140.04 |
| in the span, slb-8 along X | 8.25851 | -3580.62 | -3566.02 |
| over a support, slb-8 along Y | -113.046 | 7552.97 | 7572.25 |
| in the span, slb-8 along Y | 100.788 | -1196.36 | -1109.82 |
| over a support, slb-9 along X | -34.7485 | 7280.38 | 7083.63 |
| in the span, slb-9 along X | -9.20237 | -3562.99 | -3532.22 |
| over a support, slb-9 along Y | -9.85166 | 4287.44 | 4180.18 |
| in the span, slb-9 along Y | 15.1561 | -2316.22 | -2261.07 |
| over a support, slb-10 along X | -24.8672 | 5741.48 | 5592.97 |
| in the span, slb-10 along X | 6.66169 | -3256.95 | -3259.20 |
| over a support, slb-10 along Y | 16.8975 | 3380.58 | 3315.64 |
| in the span, slb-10 along Y | 1.13503 | -1586.97 | -1553.88 |
| over a support, slb-11 along X | -43.6305 | 8574.96 | 8286.21 |
| in the span, slb-11 along X | -2.02474 | -4698.69 | -4678.01 |
| over a support, slb-11 along Y | -9.72223 | 3901.09 | 3801.50 |
| in the span, slb-11 along Y | 0.530398 | -1899.33 | -1888.46 |
| over a support, slb-12 along X | 20.8159 | 5847.00 | 5709.22 |
| in the span, slb-12 along X | 2.25866 | -4289.36 | -4296.81 |
| over a support, slb-12 along Y | 15.2870 | 3188.69 | 3097.21 |
| in the span, slb-12 along Y | -3.38114 | -3733.98 | -3767.97 |
| over a support, slb-13 along X | -44.0293 | 8783.55 | 8552.80 |
| in the span, slb-13 along X | 7.92638 | -5523.71 | -5524.30 |
| over a support, slb-13 along Y | -12.5579 | 3763.77 | 3655.50 |
| in the span, slb-13 along Y | -8.59676 | -4579.60 | -4607.47 |

## Acceptance checks

1 acceptance checks fail:

- item 9: house, moments of the slabs, N*mm per mm: against the formulas

# suanPan `01880e6`: `/home/runner/work/_temp/suanPan-01880e6-linux-arm64/suanPan`

## 2. ref-01 and ref-02 against hand formulas (plus ref-05)

- `ref-01`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-log`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-np`: exit 0, 0.01 s
- `ref-02-log`: exit 0, 0.01 s
- `ref-02-np`: exit 0, 0.01 s
- `ref-02`: exit 0, 0.01 s
- `ref-02-n4`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-02-cons`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-05`: exit 0, 0.01 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-01 tip deflection, mm (-U3 of node 5) | 0.960000 | 0.960000 | +0.000% | 0.500% | pass |
| ref-01 reaction, N (RF3 of node 1) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 0 mm, N*mm (S[2]) | 3.00000e7 | 3.00000e7 | +0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 750 mm, N*mm (S[2]) | 2.25000e7 | 2.25000e7 | -0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 1500 mm, N*mm (S[2]) | 1.50000e7 | 1.50000e7 | -0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 2250 mm, N*mm (S[2]) | 7500000 | 7500000 | +0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 3000 mm, N*mm (S[2]) | 0 | 0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 1, N (B31 records no shear) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 2, N (B31 records no shear) | 10000.00 | 10000.0 | -0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 3, N (B31 records no shear) | 10000.00 | 10000.0 | -0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 4, N (B31 records no shear) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01: `-nu -nc -np` gives the same recorder files as `-nu -nc` (identical) | 0 | 0 | +0.000% | 0.000% | pass |
| ref-02: `-nu -nc -np` gives the same recorder files as `-nu -nc` (identical) | 0 | 0 | +0.000% | 0.000% | pass |
| ref-02 mid-span deflection, mm (-U3 of node 9) | 1.79438 | 1.80000 | -0.312% | 0.500% | pass |
| ref-02 reaction at node 1, N (RF3 minus the load at the node) (RF3 itself 28125.0) | 30000.0 | 30000.0 | +0.000% | 0.500% | pass |
| ref-02 reaction at node 17, N (RF3 minus the load at the node) (RF3 itself 28125.0) | 30000.0 | 30000.0 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 0 mm, N*mm (S[2]) | 0 | 0 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 1500 mm, N*mm (S[2]) | 3.37500e7 | 3.37500e7 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 3000 mm, N*mm (S[2]) | 4.50000e7 | 4.50000e7 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 4500 mm, N*mm (S[2]) | 3.37500e7 | 3.37500e7 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 6000 mm, N*mm (S[2]) | 0 | 0 | +0.000% | 0.500% | pass |
| ref-02-n4 mid-span deflection, mm (lineudl3d, 4 sub-elements) (lumping alone predicts 1.71000) | 1.71000 | 1.80000 | -5.000% | 0.500% | differs (finding) |
| ref-02-n4 \|M\| at mid-span, N*mm (S[2] of element 2 at node 3) | 4.50000e7 | 4.50000e7 | +0.000% | 0.500% | pass |
| ref-02-cons mid-span deflection, mm (consistent nodal loads, 4 sub-elements) | 1.80000 | 1.80000 | +0.000% | 0.500% | pass |
| ref-02-cons \|M\| at mid-span, N*mm (S[2] of element 2 at node 3) | 4.68750e7 | 4.50000e7 | +4.167% | 0.500% | differs (finding) |
| ref-05 sway, mm (U1 of node 5) | 0.554719 | 0.547073 | +1.398% | 2.000% | pass |
| ref-05 \|M\| left base, N*mm (S[2]) | 1.79741e7 | 1.77806e7 | +1.089% | 2.000% | pass |
| ref-05 \|M\| right base, N*mm (S[2]) | 1.76165e7 | 1.77806e7 | -0.923% | 2.000% | pass |
| ref-05 \|M\| left column at the beam, N*mm (S[2]) | 1.22803e7 | 1.22194e7 | +0.498% | 2.000% | pass |
| ref-05 \|M\| right column at the beam, N*mm (S[2]) | 1.21291e7 | 1.22194e7 | -0.739% | 2.000% | pass |
| ref-05 \|horizontal reaction\| at node 1, N | 10084.8 | 10000.0 | +0.848% | 2.000% | pass |
| ref-05 \|horizontal reaction\| at node 6, N | 9915.20 | 10000.0 | -0.848% | 2.000% | pass |

## 3. B31 `Element S` components, signs and axes (cantilever along +X, local z = global Z)

Each load at the tip node, + and -. `S` at x = 0 (first point of element 1) divided by the statics value at the support (Fx; Fy*L; Fz*L; the moment itself). RF = support force at node 1.

- `sign-+Fx`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fx`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Fy`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fy`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Fz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Mx`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Mx`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+My`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--My`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Mz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Mz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| load at the tip | S at x = 0: S[0], S[1], S[2] | RF of node 1 (U1..UR3) | U of node 5 (U1..UR3) |
| --- | --- | --- | --- |
| +Fx | 10000.0, -4.63842e-11, -1.33475e-11 | -10000.0, 0, 2.15412e-30, 0, 1.33475e-11, 4.63842e-11 | 0.00666667, 3.10827e-18, 7.12077e-19, 0, -4.74718e-22, 2.07218e-21 |
| -Fx | -10000.0, 4.63842e-11, 1.33475e-11 | 10000.0, 0, -2.15412e-30, 0, -1.33475e-11, -4.63842e-11 | -0.00666667, -3.10827e-18, -7.12077e-19, 0, 4.74718e-22, -2.07218e-21 |
| +Fy | 2.51248e-11, 3.00000e7, -3.81760e-10 | -2.88672e-12, -10000.0, -1.66446e-12, 0, 6.03522e-10, -3.00000e7 | 3.10827e-18, 2.66667, -1.90972e-17, 0, 9.54861e-21, 0.00133333 |
| -Fy | -2.51248e-11, -3.00000e7, 3.81760e-10 | 2.88672e-12, 10000.0, 1.66446e-12, 0, -6.03522e-10, 3.00000e7 | -3.10827e-18, -2.66667, 1.90972e-17, 0, -9.54861e-21, -0.00133333 |
| +Fz | -3.52429e-12, -3.41970e-10, -3.00000e7 | -2.44026e-12, 1.13851e-13, -10000.0, 0, 3.00000e7, 4.91281e-10 | 7.12077e-19, -1.90972e-17, 0.960000, 0, -4.80000e-4, -9.54861e-21 |
| -Fz | 3.52429e-12, 3.41970e-10, 3.00000e7 | 2.44026e-12, -1.13851e-13, 10000.0, 0, -3.00000e7, -4.91281e-10 | -7.12077e-19, 1.90972e-17, -0.960000, 0, 4.80000e-4, 9.54861e-21 |
| +Mx | 0, 0, 0 | 0, 0, 0, -1000000, 0, 0 | 0, 0, 0, 8.00000e-9, 0, 0 |
| -Mx | 0, 0, 0 | 0, 0, 0, 1000000, 0, 0 | 0, 0, 0, -8.00000e-9, 0, 0 |
| +My | 6.53699e-13, 1.81899e-11, 1.00000e7 | 6.10123e-13, 3.21082e-14, 9.98552e-8, 0, -1.00000e7, -2.44137e-11 | -4.74718e-19, 9.54861e-18, -0.480000, 0, 3.20000e-4, 6.36574e-21 |
| -My | -6.53699e-13, -1.81899e-11, -1.00000e7 | -6.10123e-13, -3.21082e-14, -9.98552e-8, 0, 1.00000e7, 2.44137e-11 | 4.74718e-19, -9.54861e-18, 0.480000, 0, -3.20000e-4, -6.36574e-21 |
| +Mz | -2.18847e-12, 1.00000e7, -2.32490e-11 | -3.14021e-12, -3.59242e-8, 2.96762e-13, 0, -8.71292e-11, -1.00000e7 | 2.07218e-18, 1.33333, -9.54861e-18, 0, 6.36574e-21, 8.88889e-4 |
| -Mz | 2.18847e-12, -1.00000e7, 2.32490e-11 | 3.14021e-12, 3.59242e-8, -2.96762e-13, 0, 8.71292e-11, 1.00000e7 | -2.07218e-18, -1.33333, 9.54861e-18, 0, -6.36574e-21, -8.88889e-4 |

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| Fx: S[0] / statics, + load (sign +1) | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| Fx: S[0] flips with the load (ratio + minus ratio -) | 0 | 0 | +0.000% | 0.000% | pass |
| Fy: S[1] / statics, + load (sign +1) | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| Fy: S[1] flips with the load (ratio + minus ratio -) | 0 | 0 | +0.000% | 0.000% | pass |
| Fz: S[2] / statics, + load (sign -1) | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| Fz: S[2] flips with the load (ratio + minus ratio -) | 0 | 0 | +0.000% | 0.000% | pass |
| Mx: tip twist UR1 against T*L/(G*J), G = E/2.4, J of 300 x 500 (B31 sets its torsion stiffness to 1e3 times its largest bending/axial term) | -8.00000e-9 | 8.51858e-5 | -100.009% | 0.500% | differs (finding) |
| My: S[2] / statics, + load (sign +1) | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| My: S[2] flips with the load (ratio + minus ratio -) | 0 | 0 | +0.000% | 0.000% | pass |
| Mz: S[1] / statics, + load (sign +1) | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| Mz: S[1] flips with the load (ratio + minus ratio -) | 0 | 0 | +0.000% | 0.000% | pass |

Axes: cantilevers of section B, 10 kN at the tip, against beam theory in the member's own local axes; relative error of the tip displacement and of the tip rotation (vectors). Symmetric: the B3DL direction matrix is symmetric for that member and vector.

- `axes-pXv001sFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pXv010nFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pYv00m1sFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pYv001nFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv100sFx`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv100sFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv010nFy`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv010nFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-122v21m2sFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-122v001nFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-05-xz`: exit 0, 0.01 s
- `frame-yz-sym`: exit 0, 0.01 s
- `frame-yz-nonsym`: exit 0, 0.01 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| axes +X, v = 0 0 1 (symmetric), Fz: tip displacement, relative error (suanPan 7.12077e-19, -1.90972e-17, 0.960000, 0, -4.80000e-4, -9.54861e-21; theory 0, 0, 0.960000, 0, -4.80000e-4, 0) | 9.06566e-13 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 0 1 (symmetric), Fz: tip rotation, relative error | 5.96650e-13 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 1 0 (not symmetric), Fz: tip displacement, relative error (suanPan 3.10827e-18, 1.90972e-17, 2.66667, 0, -0.00133333, 9.54861e-21; theory 0, 0, 2.66667, 0, -0.00133333, 0) | 3.38563e-13 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 1 0 (not symmetric), Fz: tip rotation, relative error | 2.28008e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 -1 (symmetric), Fz: tip displacement, relative error (suanPan 1.90972e-17, -7.12077e-19, 0.960000, 4.80000e-4, 0, -9.54861e-21; theory 0, 0, 0.960000, 4.80000e-4, 0, 0) | 9.06566e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 -1 (symmetric), Fz: tip rotation, relative error | 5.96650e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 1 (not symmetric), Fz: tip displacement, relative error (suanPan -1.90972e-17, -7.12077e-19, 0.960000, -4.80000e-4, 0, -9.54861e-21; theory 0, 0, 0.960000, 4.80000e-4, 0, 0) | 9.06566e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 1 (not symmetric), Fz: tip rotation, relative error | 2.00000 | 0 | +200.000% | 0.500% | differs (finding) |
| axes +Z, v = 1 0 0 (symmetric), Fx: tip displacement, relative error (suanPan 0.960000, 1.90972e-17, 7.12077e-19, -9.54861e-21, 4.80000e-4, 0; theory 0.960000, 0, 0, 0, 4.80000e-4, 0) | 9.06566e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fx: tip rotation, relative error | 5.96650e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fz: tip displacement, relative error (suanPan 7.12077e-19, -3.10827e-18, 0.00666667, 2.07218e-21, 4.74718e-22, 0; theory 0, 0, 0.00666667, 0, 0, 0) | 4.78319e-16 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fz: tip rotation, relative error | 9.56638e-16 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 0 1 0 (not symmetric), Fy: tip displacement, relative error (suanPan 7.12077e-19, 0.00666667, 3.10827e-18, 2.07218e-21, 0, -4.74718e-22; theory 0, 0.960000, 0, -4.80000e-4, 0, 0) | 0.993056 | 0 | +99.306% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fy: tip rotation, relative error | 1.00000 | 0 | +100.000% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fz: tip displacement, relative error (suanPan -1.90972e-17, 3.10827e-18, 2.66667, 0.00133333, 0, 9.54861e-21; theory 0, 0, 0.00666667, 0, 0, 0) | 399.000 | 0 | +39900.000% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fz: tip rotation, relative error | 600.000 | 0 | +60000.000% | 0.500% | differs (finding) |
| axes 1 2 2, v = 2 1 -2 (symmetric), Fz: tip displacement, relative error (suanPan 0.167407, -0.802963, 0.725926, 5.09630e-4, -6.51852e-5, -1.89630e-4; theory 0.167407, -0.802963, 0.725926, 5.09630e-4, -6.51852e-5, -1.89630e-4) | 1.15643e-10 | 0 | +0.000% | 0.500% | pass |
| axes 1 2 2, v = 2 1 -2 (symmetric), Fz: tip rotation, relative error | 1.14977e-10 | 0 | +0.000% | 0.500% | pass |
| axes 1 2 2, v = 0 0 1 (not symmetric), Fz: tip displacement, relative error (suanPan -0.583697, -0.709333, 1.48207, -7.68545e-4, -1.60000e-4, -3.79259e-4; theory -0.211852, -0.423704, 0.536296, 3.20000e-4, -1.60000e-4, 0) | 1.47526 | 0 | +147.526% | 0.500% | differs (finding) |
| axes 1 2 2, v = 0 0 1 (not symmetric), Fz: tip rotation, relative error | 3.22196 | 0 | +322.196% | 0.500% | differs (finding) |
| frame-yz-sym (beam v = 0 0 -1): sway along Y, mm (ref-05: along X) (against ref-05 in the XZ plane) | 0.554719 | 0.554719 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|M\| at the base y = 0, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.79741e7 | 1.79741e7 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|M\| at the base y = 6000, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.76165e7 | 1.76165e7 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): vertical reaction at the base y = 0, N (RF3) (against ref-05 in the XZ plane) | -4068.23 | -4068.23 | +0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): vertical reaction at the base y = 6000, N (RF3) (against ref-05 in the XZ plane) | 4068.23 | 4068.23 | +0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|N\| of the beam (S[0] of element 9; ref-05: \|horizontal reaction\| at node 6), N (against ref-05 in the XZ plane) | 9915.20 | 9915.20 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): sway along Y, mm (ref-05: along X) (against ref-05 in the XZ plane) | 0.554719 | 0.554719 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): \|M\| at the base y = 0, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.79741e7 | 1.79741e7 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): \|M\| at the base y = 6000, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.76165e7 | 1.76165e7 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): vertical reaction at the base y = 0, N (RF3) (against ref-05 in the XZ plane) | 4068.23 | -4068.23 | +200.000% | 0.001% | differs (finding) |
| frame-yz-nonsym (beam v = 0 0 1): vertical reaction at the base y = 6000, N (RF3) (against ref-05 in the XZ plane) | -4068.23 | 4068.23 | -200.000% | 0.001% | differs (finding) |
| frame-yz-nonsym (beam v = 0 0 1): \|N\| of the beam (S[0] of element 9; ref-05: \|horizontal reaction\| at node 6), N (against ref-05 in the XZ plane) | 9915.20 | 9915.20 | -0.000% | 0.001% | pass |

## 4. Springs: Joint, Spring01, Spring02

- `springs-joint`: exit 0, 0.01 s
- `ref-06`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| Joint, 1000 N along X: displacement, mm | 1.00000 | 1.00000 | +0.000% | 0.500% | pass |
| Joint, 1000 N along X: other components, mm | 0 | 0 | +0.000% | 0.000% | pass |
| Joint, 1000 N along X: spring force, N (\|S[0]\|) | 1000.00 | 1000.00 | +0.000% | 0.500% | pass |
| Joint, 1000 N along Y: displacement, mm | 0.500000 | 0.500000 | +0.000% | 0.500% | pass |
| Joint, 1000 N along Y: other components, mm | 0 | 0 | +0.000% | 0.000% | pass |
| Joint, 1000 N along Y: spring force, N (\|S[1]\|) | 1000.00 | 1000.00 | +0.000% | 0.500% | pass |
| Joint, 1000 N along Z: displacement, mm | 0.333333 | 0.333333 | +0.000% | 0.500% | pass |
| Joint, 1000 N along Z: other components, mm | 0 | 0 | +0.000% | 0.000% | pass |
| Joint, 1000 N along Z: spring force, N (\|S[2]\|) | 1000.00 | 1000.00 | +0.000% | 0.500% | pass |
| ref-06 settlement of the top, mm (-U3 of node 6) | 4.25000 | 4.25000 | -0.000% | 0.500% | pass |
| ref-06 top displacement along X, mm (U1 of node 6) | 7.62500 | 7.62500 | +0.000% | 0.500% | pass |
| ref-06 spring force along X, N | 40000.0 | 40000.0 | +0.000% | 0.500% | pass |
| ref-06 axial spring force, N | 400000 | 400000 | -0.000% | 0.500% | pass |

Spring01 and Spring02 along X between node 1 (fixed) and node 2, k = 1000, 1000 N on node 2:

- `spring01-x`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring01-y`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 4 received, the matrix is probably singular. / [ERROR] Newton.cpp:101 ~> Error code 4 received.`
- `spring01-z`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring02-x`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring02-y`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 4 received, the matrix is probably singular. / [ERROR] Newton.cpp:101 ~> Error code 4 received.`
- `spring02-z`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| element | load along | exit | U of node 2 | log |
| --- | --- | --- | --- | --- |
| Spring01 | X | 0 | 1.00000, 0 | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring01 | Y | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 4 received, the matrix is probably singular. |
| Spring01 | Z | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring02 | X | 0 | 1000000, 0 | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring02 | Y | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 4 received, the matrix is probably singular. |
| Spring02 | Z | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |

## 5. Rigid link of a separate pile cap (ref-09: mpc; ref-09-stiff: stiff B31) and a B31 column on an S4 raft

- `ref-09`: exit 0, 0.01 s
- `ref-09-stiff`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `raft-column`: exit 0, 0.02 s

Spring forces (|Fz|, N), Joint 401/404 at x = -1500, 402/403 at x = +1500: 401: 108333; 402: 141667; 403: 141667; 404: 108333

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-09 settlement of the node, mm (-U3) | 1.99999 | 2.00000 | -0.000% | 0.500% | pass |
| ref-09 \|rotation\| of the node, rad (UR1) | 8.88889e-4 | 8.88889e-4 | -0.000% | 0.500% | pass |
| ref-09 node displacement along X, mm (U1) | 0.999997 | 1.00000 | -0.000% | 0.500% | pass |
| ref-09 axial force of pile 11 (y = 750), N | 266666 | 266667 | -0.000% | 0.500% | pass |
| ref-09 horizontal force of pile 11, N | 19999.9 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09 axial force of pile 12 (y = 750), N | 266666 | 266667 | -0.000% | 0.500% | pass |
| ref-09 horizontal force of pile 12, N | 19999.9 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09 axial force of pile 13 (y = -750), N | 133333 | 133333 | -0.001% | 0.500% | pass |
| ref-09 horizontal force of pile 13, N | 19999.9 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09 axial force of pile 14 (y = -750), N | 133333 | 133333 | -0.001% | 0.500% | pass |
| ref-09 horizontal force of pile 14, N | 19999.9 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09 pile 11: \|u - (u_node + theta x r)\|, mm | 1.01327e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 12: \|u - (u_node + theta x r)\|, mm | 1.39023e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 13: \|u - (u_node + theta x r)\|, mm | 1.79922e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 14: \|u - (u_node + theta x r)\|, mm | 1.25380e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09-stiff settlement of the node, mm (-U3) | 2.00012 | 2.00000 | +0.006% | 0.500% | pass |
| ref-09-stiff \|rotation\| of the node, rad (UR1) | 8.88944e-4 | 8.88889e-4 | +0.006% | 0.500% | pass |
| ref-09-stiff node displacement along X, mm (U1) | 1.00001 | 1.00000 | +0.001% | 0.500% | pass |
| ref-09-stiff axial force of pile 11 (y = 750), N | 266667 | 266667 | +0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 11, N | 20000.0 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09-stiff axial force of pile 12 (y = 750), N | 266667 | 266667 | +0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 12, N | 20000.0 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09-stiff axial force of pile 13 (y = -750), N | 133333 | 133333 | -0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 13, N | 20000.0 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09-stiff axial force of pile 14 (y = -750), N | 133333 | 133333 | -0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 14, N | 20000.0 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09-stiff pile 11: \|u - (u_node + theta x r)\|, mm | 1.65728e-4 | 0 | +0.017% | 1.000% | pass |
| ref-09-stiff pile 12: \|u - (u_node + theta x r)\|, mm | 1.65728e-4 | 0 | +0.017% | 1.000% | pass |
| ref-09-stiff pile 13: \|u - (u_node + theta x r)\|, mm | 8.28641e-5 | 0 | +0.008% | 1.000% | pass |
| ref-09-stiff pile 14: \|u - (u_node + theta x r)\|, mm | 8.28641e-5 | 0 | +0.008% | 1.000% | pass |
| raft: spring force on the more loaded side, N (x = +1500) | 141667 | 141667 | +0.000% | 0.500% | pass |
| raft: spring force on the other side, N | 108333 | 108333 | +0.000% | 0.500% | pass |
| raft: sum of the four spring forces, N | 500000 | 500000 | +0.000% | 0.500% | pass |

## 6-7. ModalRecorder, ModalForceRecorder and HDF5 (ref-11, ref-12, ref-09-stiff-modal)

Readers: hdf5-pure 0.48.0.

- `ref-11`: exit 0, 0.01 s
  - ref-11 mode 1: 4 element datasets in `Mode 1/Elements`, sizes [12, 12, 12, 12]; 5 node datasets
  - ref-11 mode 2: 4 element datasets in `Mode 2/Elements`, sizes [12, 12, 12, 12]; 5 node datasets
  - ref-11 mode 3: 4 element datasets in `Mode 3/Elements`, sizes [12, 12, 12, 12]; 5 node datasets
- `ref-12`: exit signal, 1.05 s
  - `ref-12`: no `R1-Modal.h5`
  - `ref-12`: no `R2-ModalForce.h5`
  - `ref-12`: no `Eigenvalue.h5`
- `ref-12-truss`: exit 0, 0.02 s
- `ref-12-single`: exit 0, 0.01 s
- `ref-09-stiff-modal`: exit 0, 0.01 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-11 f1 from R1-Modal.h5, Hz | 6.89161 | 6.89161 | +0.000% | 1.000% | pass |
| ref-11 f2 from R1-Modal.h5, Hz | 11.4860 | 11.4860 | -0.000% | 1.000% | pass |
| ref-11 f3 from R1-Modal.h5, Hz | 137.832 | 137.832 | +0.000% | 1.000% | pass |
| ref-11: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference | 0 | 0 | +0.000% | 0.000% | pass |
| ref-11: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference (the log prints 5 significant digits) | 3.19988e-6 | 0 | +0.000% | 0.003% | pass |
| ref-11 effective mass share of mode 1 along U1 | 1.000000 | 1.00000 | -0.000% | 1.000% | pass |
| ref-11 effective mass share of mode 2 along U2 | 1.00000 | 1.00000 | +0.000% | 1.000% | pass |
| ref-11 effective mass share of mode 3 along U3 | 1.000000 | 1.00000 | -0.000% | 1.000% | pass |
| ref-11: modes in R2-ModalForce.h5 | 3.00000 | 3.00000 | +0.000% | 0.000% | pass |
| ref-11 mode 1: \|K*phi - omega^2*m*phi\| at node 5, relative | 5.73405e-11 | 0 | +0.000% | 0.000% | pass |
| ref-11 mode 2: \|K*phi - omega^2*m*phi\| at node 5, relative | 2.90413e-10 | 0 | +0.000% | 0.000% | pass |
| ref-11 mode 3: \|K*phi - omega^2*m*phi\| at node 5, relative | 2.62449e-10 | 0 | +0.000% | 0.000% | pass |
| ref-12 f1 from log, Hz | none | 5.24604 | - | 1.000% | differs (finding) |
| ref-12 f2 from log, Hz | none | 13.7343 | - | 1.000% | differs (finding) |
| ref-12-truss f1 from R1-Modal.h5, Hz | 5.24604 | 5.24604 | +0.000% | 1.000% | pass |
| ref-12-truss f2 from R1-Modal.h5, Hz | 13.7343 | 13.7343 | -0.000% | 1.000% | pass |
| ref-12-truss: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference | 0 | 0 | +0.000% | 0.000% | pass |
| ref-12-truss: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference (the log prints 5 significant digits) | 8.69817e-6 | 0 | +0.001% | 0.003% | pass |
| ref-12-truss \|participation factor\| of mode 1, t^0.5 | 6.15537 | 6.15537 | +0.000% | 1.000% | pass |
| ref-12-truss effective mass of mode 1, t | 37.8885 | 37.8885 | +0.000% | 1.000% | pass |
| ref-12-truss \|participation factor\| of mode 2, t^0.5 | 1.45309 | 1.45309 | -0.000% | 1.000% | pass |
| ref-12-truss effective mass of mode 2, t | 2.11146 | 2.11146 | -0.000% | 1.000% | pass |
| ref-12-single f1 from R1-Modal.h5, Hz | 5.24604 | 5.24604 | +0.000% | 1.000% | pass |
| ref-12-single f2 from R1-Modal.h5, Hz | 13.7343 | 13.7343 | -0.000% | 1.000% | pass |
| ref-12-single: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference | 0 | 0 | +0.000% | 0.000% | pass |
| ref-12-single: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference (the log prints 5 significant digits) | 8.69837e-6 | 0 | +0.001% | 0.003% | pass |
| ref-12-single \|participation factor\| of mode 1, t^0.5 | 6.15537 | 6.15537 | +0.000% | 1.000% | pass |
| ref-12-single effective mass of mode 1, t | 37.8885 | 37.8885 | +0.000% | 1.000% | pass |
| ref-12-single \|participation factor\| of mode 2, t^0.5 | 1.45309 | 1.45309 | -0.000% | 1.000% | pass |
| ref-12-single effective mass of mode 2, t | 2.11146 | 2.11146 | -0.000% | 1.000% | pass |
| ref-09-stiff-modal f1 from R1-Modal.h5, Hz | 14.2352 | 14.2353 | -0.000% | 1.000% | pass |
| ref-09-stiff-modal f2 from R1-Modal.h5, Hz | 14.2352 | 14.2353 | -0.000% | 1.000% | pass |
| ref-09-stiff-modal f3 from R1-Modal.h5, Hz | 31.8300 | 31.8310 | -0.003% | 1.000% | pass |
| ref-09-stiff-modal: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference | 0 | 0 | +0.000% | 0.000% | pass |
| ref-09-stiff-modal: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference (the log prints 5 significant digits) | 5.58372e-6 | 0 | +0.001% | 0.003% | pass |

## 8. Repeatability: the same model twice, recorder files compared byte by byte

- `repeat-ref-02-m0-a`: exit 0, 0.01 s
- `repeat-ref-02-m0-b`: exit 0, 0.01 s
- `repeat-ref-02-m1-a`: exit 0, 0.01 s
- `repeat-ref-02-m1-b`: exit 0, 0.01 s
- `repeat-ref-02-m2-a`: exit 0, 0.01 s
- `repeat-ref-02-m2-b`: exit 0, 0.01 s
- `repeat-ref-02-m3-a`: exit 0, 0.02 s
- `repeat-ref-02-m3-b`: exit 0, 0.02 s
- `repeat-ref-05-m0-a`: exit 0, 0.01 s
- `repeat-ref-05-m0-b`: exit 0, 0.01 s
- `repeat-ref-05-m1-a`: exit 0, 0.01 s
- `repeat-ref-05-m1-b`: exit 0, 0.01 s
- `repeat-ref-05-m2-a`: exit 0, 0.01 s
- `repeat-ref-05-m2-b`: exit 0, 0.01 s
- `repeat-ref-05-m3-a`: exit 0, 0.01 s
- `repeat-ref-05-m3-b`: exit 0, 0.01 s
- `repeat-raft-column-m0-a`: exit 0, 0.02 s
- `repeat-raft-column-m0-b`: exit 0, 0.02 s
- `repeat-raft-column-m1-a`: exit 0, 0.01 s
- `repeat-raft-column-m1-b`: exit 0, 0.02 s
- `repeat-raft-column-m2-a`: exit 0, 0.01 s
- `repeat-raft-column-m2-b`: exit 0, 0.02 s
- `repeat-raft-column-m3-a`: exit 0, 0.02 s
- `repeat-raft-column-m3-b`: exit 0, 0.02 s

| model | mode | two runs identical | first differing file | time 1, s | time 2, s | same as default |
| --- | --- | --- | --- | --- | --- | --- |
| ref-02 | default | yes | - | 0.013 | 0.013 | - |
| ref-02 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.013 | 0.014 | yes |
| ref-02 | same + set num_threads 1 | yes | - | 0.013 | 0.014 | yes |
| ref-02 | same + taskset -c 0 | yes | - | 0.017 | 0.016 | yes |
| ref-05 | default | yes | - | 0.012 | 0.011 | - |
| ref-05 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.012 | 0.011 | yes |
| ref-05 | same + set num_threads 1 | yes | - | 0.011 | 0.012 | yes |
| ref-05 | same + taskset -c 0 | yes | - | 0.014 | 0.014 | yes |
| raft-column | default | yes | - | 0.017 | 0.017 | - |
| raft-column | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.015 | 0.015 | yes |
| raft-column | same + set num_threads 1 | yes | - | 0.015 | 0.015 | yes |
| raft-column | same + taskset -c 0 | yes | - | 0.020 | 0.020 | yes |

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-02: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |
| ref-05: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |

## 9. A beam with true torsion: EB31OS alone, in a grid and in a whole house

Cantilevers of section B: 10 kN and a torque of 1 kN*m at the tip. `BEAMS` of the first element: N; Mz at its two ends; My at both; torsion at both; the last two (warping) are not compared.

- `os-pXv001sFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `os-pYv00m1sFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `os-pZv100sFx`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `os-pZv100sFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `os-122v21m2sFz`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| EB31OS +X, v = 0 0 1 (symmetric), Fz: tip displacement, relative error (suanPan 0, 0, 0.960000; theory 0, 0, 0.960000) | 1.27213e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +X, v = 0 0 1 (symmetric), Fz: tip rotation with the twist, relative error (suanPan 8.51858e-5, -4.80000e-4, 0; theory 8.51858e-5, -4.80000e-4, 0) | 8.23614e-14 | 0 | +0.000% | 0.000% | pass |
| EB31OS +X, v = 0 0 1 (symmetric), Fz: `BEAMS` of element 1, relative error (suanPan 0, 0, 0, 3.00000e7, -2.25000e7, -1000000, 1000000; theory 0, 0, 0, 3.00000e7, -2.25000e7, -1000000, 1000000) | 6.30975e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Y, v = 0 0 -1 (symmetric), Fz: tip displacement, relative error (suanPan 0, 0, 0.960000; theory 0, 0, 0.960000) | 1.27213e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Y, v = 0 0 -1 (symmetric), Fz: tip rotation with the twist, relative error (suanPan 4.80000e-4, 8.51858e-5, 0; theory 4.80000e-4, 8.51858e-5, 0) | 8.23614e-14 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Y, v = 0 0 -1 (symmetric), Fz: `BEAMS` of element 1, relative error (suanPan 0, 0, 0, -3.00000e7, 2.25000e7, -1000000, 1000000; theory 0, 0, 0, -3.00000e7, 2.25000e7, -1000000, 1000000) | 6.30975e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fx: tip displacement, relative error (suanPan 0.960000, 0, 0; theory 0.960000, 0, 0) | 1.27213e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fx: tip rotation with the twist, relative error (suanPan 0, 4.80000e-4, 8.51858e-5; theory 0, 4.80000e-4, 8.51858e-5) | 8.23614e-14 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fx: `BEAMS` of element 1, relative error (suanPan 0, 0, 0, 3.00000e7, -2.25000e7, -1000000, 1000000; theory 0, 0, 0, 3.00000e7, -2.25000e7, -1000000, 1000000) | 6.30975e-13 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fz: tip displacement, relative error (suanPan 0, 0, 0.00666667; theory 0, 0, 0.00666667) | 0 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fz: tip rotation with the twist, relative error (suanPan 0, 0, 8.51858e-5; theory 0, 0, 8.51858e-5) | 1.98867e-14 | 0 | +0.000% | 0.000% | pass |
| EB31OS +Z, v = 1 0 0 (symmetric), Fz: `BEAMS` of element 1, relative error (suanPan 10000.0, 0, 0, 0, 0, -1000000, 1000000; theory 10000.0, 0, 0, 0, 0, -1000000, 1000000) | 8.34677e-14 | 0 | +0.000% | 0.000% | pass |
| EB31OS 1 2 2, v = 2 1 -2 (symmetric), Fz: tip displacement, relative error (suanPan 0.167407, -0.802963, 0.725926; theory 0.167407, -0.802963, 0.725926) | 6.87138e-14 | 0 | +0.000% | 0.000% | pass |
| EB31OS 1 2 2, v = 2 1 -2 (symmetric), Fz: tip rotation with the twist, relative error (suanPan 5.38025e-4, -8.39465e-6, -1.32839e-4; theory 5.38025e-4, -8.39465e-6, -1.32839e-4) | 5.17211e-14 | 0 | +0.000% | 0.000% | pass |
| EB31OS 1 2 2, v = 2 1 -2 (symmetric), Fz: `BEAMS` of element 1, relative error (suanPan 6666.67, -1.00000e7, 7500000, -2.00000e7, 1.50000e7, -1000000, 1000000; theory 6666.67, -1.00000e7, 7500000, -2.00000e7, 1.50000e7, -1000000, 1000000) | 5.59690e-13 | 0 | +0.000% | 0.000% | pass |

Grid: a cross beam on the middle of a main beam, 100 kN where they meet. The torsion of the main beam is what bends the end of the cross beam. All bars of a node share the warping freedom, so the two elements at the joint twist less easily: by 1/72 of the half of the main beam in 8 elements.

- `os-grid`: exit 0, 0.01 s
- `b31-grid`: exit 0, 0.01 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| grid, EB31OS: settlement of the joint, mm (-U3) | 1.10620 | 1.10658 | -0.035% | 0.500% | pass |
| grid, EB31OS: turn of the joint, rad (UR1) | 3.30754e-4 | 3.31860e-4 | -0.333% | 0.500% | pass |
| grid, EB31OS: torsion in the left half of the main beam, N*mm | 3940791 | 3895721 | +1.157% | 2.000% | pass |
| grid, EB31OS: torsion in the right half of the main beam, N*mm | 3940791 | 3895721 | +1.157% | 2.000% | pass |
| grid, EB31OS: moment at the end of the cross beam, N*mm (twice the torsion) | 7881582 | 7791442 | +1.157% | 2.000% | pass |
| grid, B31: turn of the joint, rad (UR1) (the torsion of B31 is rigid) | 1.39309e-7 | 3.31860e-4 | -99.958% | 0.500% | differs (finding) |
| grid, B31: moment at the end of the cross beam, N*mm | 3.48274e7 | 7791442 | +346.995% | 2.000% | differs (finding) |

A whole house (`models/house.sp`): 1134 nodes, 523 bars, 850 plates, 57 piles. The numbers of suanPan stand against the same formulas written again apart from it (the largest difference of a kind over its largest number) and against a separate calculation with other plates and bars.

- `house`: exit 0, 0.84 s
- `house-b31`: exit 0, 0.92 s
- `house-modal`: exit 0, 4.05 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| house, settlements of the slabs, mm: against the formulas | 4.03848e-8 | 0 | +0.000% | 0.001% | pass |
| house, settlements of the slabs, mm: against the separate calculation | 0.00548257 | 0 | +0.548% | 1.000% | pass |
| house, forces of the piles, N: against the formulas | 4.15278e-8 | 0 | +0.000% | 0.001% | pass |
| house, forces of the piles, N: against the separate calculation | 4.57443e-4 | 0 | +0.046% | 1.000% | pass |
| house, end forces of the beams and columns, N and N*mm: against the formulas | 1.01275e-8 | 0 | +0.000% | 0.001% | pass |
| house, end forces of the beams and columns, N and N*mm: against the separate calculation | 0.0268263 | 0 | +2.683% | 3.000% | pass |
| house, moments of the slabs, N*mm per mm: against the formulas | 0.999792 | 0 | +99.979% | 0.001% | **FAIL** |
| house, moments of the slabs, N*mm per mm: against the separate calculation | 0.999792 | 0 | +99.979% | 8.000% | differs (finding) |
| house: the forces of all piles together, N (the loads) | -5664698 | -5664698 | +0.000% | 0.000% | pass |
| house-b31, settlements of the slabs, mm: against the formulas | 4.35166e-9 | 0 | +0.000% | 0.001% | pass |
| house-b31, settlements of the slabs, mm: against the separate calculation | 0.0829163 | 0 | +8.292% | 1.000% | differs (finding) |
| house-b31, forces of the piles, N: against the formulas | 3.96538e-8 | 0 | +0.000% | 0.001% | pass |
| house-b31, forces of the piles, N: against the separate calculation | 0.0452046 | 0 | +4.520% | 1.000% | differs (finding) |
| house-b31, moments of the slabs, N*mm per mm: against the formulas | 1.00444 | 0 | +100.444% | 0.001% | differs (finding) |
| house-b31, moments of the slabs, N*mm per mm: against the separate calculation | 1.00001 | 0 | +100.001% | 8.000% | differs (finding) |
| house, frequency 1, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 1.47566) | 1.47593 | 1.47593 | +0.000% | 0.010% | pass |
| house, frequency 2, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 1.49237) | 1.49243 | 1.49243 | -0.000% | 0.010% | pass |
| house, frequency 3, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 1.65003) | 1.64723 | 1.64723 | +0.000% | 0.010% | pass |
| house, frequency 4, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 3.70355) | 3.72082 | 3.72082 | +0.000% | 0.010% | pass |
| house, frequency 5, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 3.76254) | 3.77214 | 3.77214 | -0.000% | 0.010% | pass |
| house, frequency 6, the loads taken as masses, from Eigenvalue.h5, Hz (separate calculation 3.83885) | 3.85669 | 3.85669 | +0.000% | 0.010% | pass |

| the house with EB31OS | suanPan | formulas | separate calculation |
| --- | --- | --- | --- |
| lowest point of slb-1 | -9.83415 | -9.83415 | -9.85324 |
| lowest point of slb-2 | -11.6402 | -11.6402 | -11.7014 |
| lowest point of slb-3 | -9.20538 | -9.20538 | -9.22212 |
| lowest point of slb-4 | -10.0822 | -10.0822 | -10.1464 |
| lowest point of slb-5 | -9.02292 | -9.02292 | -9.05937 |
| lowest point of slb-6 | -9.62560 | -9.62560 | -9.62960 |
| lowest point of slb-7 | -8.21557 | -8.21557 | -8.20578 |
| lowest point of slb-8 | -8.72388 | -8.72388 | -8.71888 |
| lowest point of slb-9 | -9.23365 | -9.23365 | -9.23939 |
| lowest point of slb-10 | -8.06657 | -8.06657 | -8.08052 |
| lowest point of slb-11 | -8.69912 | -8.69912 | -8.72991 |
| lowest point of slb-12 | -8.33438 | -8.33438 | -8.37349 |
| lowest point of slb-13 | -9.06776 | -9.06776 | -9.11083 |
| moment of bem-28 | -6.04846e7 | -6.04846e7 | -6.19347e7 |
| moment of bem-24 | -5.94197e7 | -5.94197e7 | -6.06034e7 |
| moment of bem-32 | -5.85592e7 | -5.85592e7 | -5.97157e7 |
| moment of bem-33 | 5.35832e7 | 5.35832e7 | 5.33887e7 |
| moment of bem-15 | 5.14983e7 | 5.14983e7 | 5.22757e7 |
| moment of bem-29 | 5.12584e7 | 5.12584e7 | 5.13234e7 |
| moment of bem-25 | 5.11273e7 | 5.11273e7 | 5.08537e7 |
| moment of bem-34 | -4.42587e7 | -4.42587e7 | -4.51993e7 |
| moment of bem-14 | -4.24448e7 | -4.24448e7 | -4.41063e7 |
| moment of bem-6 | -4.20622e7 | -4.20622e7 | -4.28653e7 |
| moment of bem-13 | 4.11782e7 | 4.11782e7 | 4.17474e7 |
| moment of bem-21 | 3.98567e7 | 3.98567e7 | 3.97530e7 |
| moment of bem-20 | -3.96272e7 | -3.96272e7 | -4.04698e7 |
| moment of bem-17 | 3.87206e7 | 3.87206e7 | 3.88935e7 |
| moment of ftg-31 | -3.63457e7 | -3.63457e7 | -3.64435e7 |
| moment of bem-8 | 3.59556e7 | 3.59556e7 | 3.74668e7 |
| torsion of bem-2 | -6766774 | -6766774 | -6429409 |
| torsion of bem-6 | 6720022 | 6720022 | 6089535 |
| torsion of bem-31 | 6683319 | 6683319 | 6469899 |
| torsion of bem-25 | 6604790 | 6604790 | 5558832 |
| torsion of bem-34 | -6590524 | -6590524 | -6422476 |
| torsion of bem-20 | 6246844 | 6246844 | 6097171 |
| axial force of col-7 | -339528 | -339528 | -339659 |
| axial force of col-8 | -309001 | -309001 | -309074 |
| axial force of col-12 | -301609 | -301609 | -301761 |
| axial force of col-9 | -291442 | -291442 | -291527 |
| over a support, slb-1 along X | 11.9748 | 5262.83 | 5095.18 |
| in the span, slb-1 along X | -7.74229 | -5336.27 | -5373.78 |
| over a support, slb-1 along Y | 4.28199 | 5366.33 | 5217.43 |
| in the span, slb-1 along Y | 16.6012 | -5999.38 | -6028.34 |
| over a support, slb-2 along X | 11.4679 | 8788.13 | 8752.84 |
| in the span, slb-2 along X | 2.77743 | -8101.51 | -8113.00 |
| over a support, slb-2 along Y | 28.0018 | 6190.34 | 5988.53 |
| in the span, slb-2 along Y | -1.87104 | -8994.07 | -9014.27 |
| over a support, slb-3 along X | -9.91538 | 4889.41 | 4846.32 |
| in the span, slb-3 along X | 2.60214 | 263.724 | 337.416 |
| over a support, slb-3 along Y | -17.9678 | 5658.73 | 5560.78 |
| in the span, slb-3 along Y | -30.2157 | -3886.26 | -3869.32 |
| over a support, slb-4 along X | -6.55890 | 5130.23 | 4967.21 |
| in the span, slb-4 along X | -7.34164 | -6900.60 | -6929.12 |
| over a support, slb-4 along Y | -27.6561 | 6043.99 | 5887.58 |
| in the span, slb-4 along Y | 5.54355 | -6599.46 | -6638.73 |
| over a support, slb-5 along X | 112.741 | 6981.58 | 6675.30 |
| in the span, slb-5 along X | 9.06925 | -5201.08 | -5175.39 |
| over a support, slb-5 along Y | 20.3003 | 7580.74 | 7741.25 |
| in the span, slb-5 along Y | -19.9875 | -4699.92 | -4587.33 |
| over a support, slb-6 along X | -78.1778 | 5910.89 | 5882.25 |
| in the span, slb-6 along X | 459.312 | -4299.84 | -4121.39 |
| over a support, slb-6 along Y | -34.4955 | 8500.89 | 7937.09 |
| in the span, slb-6 along Y | 63.8443 | -2103.00 | -1694.68 |
| over a support, slb-7 along X | 20.9630 | 4450.75 | 4423.62 |
| in the span, slb-7 along X | -14.9471 | 1020.10 | 1067.04 |
| over a support, slb-7 along Y | 28.6895 | 6840.02 | 6840.06 |
| in the span, slb-7 along Y | -129.351 | -1463.52 | -1266.09 |
| over a support, slb-8 along X | 122.122 | 5189.81 | 5140.04 |
| in the span, slb-8 along X | 8.25851 | -3580.62 | -3566.02 |
| over a support, slb-8 along Y | -113.046 | 7552.97 | 7572.25 |
| in the span, slb-8 along Y | 100.788 | -1196.36 | -1109.82 |
| over a support, slb-9 along X | -34.7485 | 7280.38 | 7083.63 |
| in the span, slb-9 along X | -9.20237 | -3562.99 | -3532.22 |
| over a support, slb-9 along Y | -9.85166 | 4287.44 | 4180.18 |
| in the span, slb-9 along Y | 15.1561 | -2316.22 | -2261.07 |
| over a support, slb-10 along X | -24.8672 | 5741.48 | 5592.97 |
| in the span, slb-10 along X | 6.66169 | -3256.95 | -3259.20 |
| over a support, slb-10 along Y | 16.8975 | 3380.58 | 3315.64 |
| in the span, slb-10 along Y | 1.13503 | -1586.97 | -1553.88 |
| over a support, slb-11 along X | -43.6305 | 8574.96 | 8286.21 |
| in the span, slb-11 along X | -2.02474 | -4698.69 | -4678.01 |
| over a support, slb-11 along Y | -9.72223 | 3901.09 | 3801.50 |
| in the span, slb-11 along Y | 0.530398 | -1899.33 | -1888.46 |
| over a support, slb-12 along X | 20.8159 | 5847.00 | 5709.22 |
| in the span, slb-12 along X | 2.25866 | -4289.36 | -4296.81 |
| over a support, slb-12 along Y | 15.2870 | 3188.69 | 3097.21 |
| in the span, slb-12 along Y | -3.38114 | -3733.98 | -3767.97 |
| over a support, slb-13 along X | -44.0293 | 8783.55 | 8552.80 |
| in the span, slb-13 along X | 7.92638 | -5523.71 | -5524.30 |
| over a support, slb-13 along Y | -12.5579 | 3763.77 | 3655.50 |
| in the span, slb-13 along Y | -8.59676 | -4579.60 | -4607.47 |

## Acceptance checks

1 acceptance checks fail:

- item 9: house, moments of the slabs, N*mm per mm: against the formulas

