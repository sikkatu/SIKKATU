# S-SUANPAN run on x86

- Linux 7.0.0-1020-azure x86_64
- C library: glibc 2.39
- rustc 1.99.0 (b940084d7 2026-09-28)
- CPUs: 4

## 1. Installations

### 4.3: `/home/runner/.cache/sikkatu/suanpan/4.3-x86`

- size of the folder: 74M; binary: 57161937 bytes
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
	linux-vdso.so.1 (0x00007ff7c5fb6000)
	libtbb.so.12 => not found
	libgomp.so.1 => /lib/x86_64-linux-gnu/libgomp.so.1 (0x00007ff7c28c8000)
	libgfortran.so.5 => /lib/x86_64-linux-gnu/libgfortran.so.5 (0x00007ff7c2400000)
	libstdc++.so.6 => /lib/x86_64-linux-gnu/libstdc++.so.6 (0x00007ff7c2000000)
	libm.so.6 => /lib/x86_64-linux-gnu/libm.so.6 (0x00007ff7c27df000)
	libgcc_s.so.1 => /lib/x86_64-linux-gnu/libgcc_s.so.1 (0x00007ff7c27b1000)
	libc.so.6 => /lib/x86_64-linux-gnu/libc.so.6 (0x00007ff7c1c00000)
	/lib64/ld-linux-x86-64.so.2 (0x00007ff7c5fb8000)
```

### 01880e6: `/home/runner/work/_temp/suanPan-01880e6-linux-amd64`

- size of the folder: 63M; binary: 58004217 bytes
- sha256 of the archive: `b66d48bd18524295b59ba03081142e169dd04085174bbbe65ba4b18e87228367`, the same as in third_party/suanpan.sha256
- build: suanPan commit 01880e669888c66078920454fb3fa5f8597e5bfd;runner ubuntu-24.04, ldd (Ubuntu GLIBC 2.39-0ubuntu8.12) 2.39;build seconds 733;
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
	linux-vdso.so.1 (0x00007f9d16b39000)
	libtbb.so.12 => /home/runner/work/_temp/suanPan-01880e6-linux-amd64/libtbb.so.12 (0x00007f9d1337a000)
	libgomp.so.1 => /home/runner/work/_temp/suanPan-01880e6-linux-amd64/libgomp.so.1 (0x00007f9d1331f000)
	libgfortran.so.5 => /home/runner/work/_temp/suanPan-01880e6-linux-amd64/libgfortran.so.5 (0x00007f9d12e00000)
	libstdc++.so.6 => /home/runner/work/_temp/suanPan-01880e6-linux-amd64/libstdc++.so.6 (0x00007f9d12a00000)
	libm.so.6 => /lib/x86_64-linux-gnu/libm.so.6 (0x00007f9d1322c000)
	libgcc_s.so.1 => /home/runner/work/_temp/suanPan-01880e6-linux-amd64/libgcc_s.so.1 (0x00007f9d131fa000)
	libc.so.6 => /lib/x86_64-linux-gnu/libc.so.6 (0x00007f9d12600000)
	/lib64/ld-linux-x86-64.so.2 (0x00007f9d16b3b000)
```

Probe built without `--features metno` (no libhdf5 here): HDF5 read by hdf5-pure only.

# suanPan `4.3`: `/home/runner/.cache/sikkatu/suanpan/4.3-x86/suanPan.sh`

## 2. ref-01 and ref-02 against hand formulas (plus ref-05)

- `ref-01`: exit 0, 0.35 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-log`: exit 0, 0.35 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-np`: exit 0, 0.32 s
- `ref-02-log`: exit 0, 0.35 s
- `ref-02-np`: exit 0, 0.33 s
- `ref-02`: exit 0, 0.34 s
- `ref-02-n4`: exit 0, 0.31 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-02-cons`: exit 0, 0.34 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-05`: exit 0, 0.34 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-01 tip deflection, mm (-U3 of node 5) | 0.960000 | 0.960000 | +0.000% | 0.500% | pass |
| ref-01 reaction, N (RF3 of node 1) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 0 mm, N*mm (S[2]) | 3.00000e7 | 3.00000e7 | +0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 750 mm, N*mm (S[2]) | 2.25000e7 | 2.25000e7 | +0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 1500 mm, N*mm (S[2]) | 1.50000e7 | 1.50000e7 | +0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 2250 mm, N*mm (S[2]) | 7500000 | 7500000 | -0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 3000 mm, N*mm (S[2]) | 0 | 0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 1, N (B31 records no shear) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 2, N (B31 records no shear) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 3, N (B31 records no shear) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 4, N (B31 records no shear) | 10000.00 | 10000.0 | -0.000% | 0.500% | pass |
| ref-01: `-nu -nc -np` gives the same recorder files as `-nu -nc` (identical) | 0 | 0 | +0.000% | 0.000% | pass |
| ref-02: `-nu -nc -np` gives the same recorder files as `-nu -nc` (identical) | 0 | 0 | +0.000% | 0.000% | pass |
| ref-02 mid-span deflection, mm (-U3 of node 9) | 1.79438 | 1.80000 | -0.312% | 0.500% | pass |
| ref-02 reaction at node 1, N (RF3 minus the load at the node) (RF3 itself 28125.0) | 30000.0 | 30000.0 | +0.000% | 0.500% | pass |
| ref-02 reaction at node 17, N (RF3 minus the load at the node) (RF3 itself 28125.0) | 30000.0 | 30000.0 | -0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 0 mm, N*mm (S[2]) | 0 | 0 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 1500 mm, N*mm (S[2]) | 3.37500e7 | 3.37500e7 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 3000 mm, N*mm (S[2]) | 4.50000e7 | 4.50000e7 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 4500 mm, N*mm (S[2]) | 3.37500e7 | 3.37500e7 | -0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 6000 mm, N*mm (S[2]) | 0 | 0 | +0.000% | 0.500% | pass |
| ref-02-n4 mid-span deflection, mm (lineudl3d, 4 sub-elements) (lumping alone predicts 1.71000) | 1.71000 | 1.80000 | -5.000% | 0.500% | differs (finding) |
| ref-02-n4 \|M\| at mid-span, N*mm (S[2] of element 2 at node 3) | 4.50000e7 | 4.50000e7 | -0.000% | 0.500% | pass |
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

- `sign-+Fx`: exit 0, 0.35 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fx`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Fy`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fy`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Fz`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Mx`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Mx`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+My`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--My`: exit 0, 0.30 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Mz`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Mz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| load at the tip | S at x = 0: S[0], S[1], S[2] | RF of node 1 (U1..UR3) | U of node 5 (U1..UR3) |
| --- | --- | --- | --- |
| +Fx | 10000.0, -4.63842e-11, 1.54614e-11 | -10000.0, 0, 0, 0, -1.54614e-11, 4.63842e-11 | 0.00666667, 3.10827e-18, 7.12077e-19, 0, -4.74718e-22, 2.07218e-21 |
| -Fx | -10000.0, 4.63842e-11, -1.54614e-11 | 10000.0, 0, 0, 0, 1.54614e-11, -4.63842e-11 | -0.00666667, -3.10827e-18, -7.12077e-19, 0, 4.74718e-22, -2.07218e-21 |
| +Fy | 1.81899e-12, 3.00000e7, 0 | 1.77486e-12, -10000.0, -9.25009e-13, 0, 4.01586e-10, -3.00000e7 | 3.10827e-18, 2.66667, -2.08333e-17, 0, 1.04167e-20, 0.00133333 |
| -Fy | -1.81899e-12, -3.00000e7, 0 | -1.77486e-12, 10000.0, 9.25009e-13, 0, -4.01586e-10, 3.00000e7 | -3.10827e-18, -2.66667, 2.08333e-17, 0, -1.04167e-20, -0.00133333 |
| +Fz | -1.13687e-13, 2.83762e-10, -3.00000e7 | 1.67895e-13, -4.05247e-13, -10000.0, 0, 3.00000e7, -1.25331e-10 | 7.12077e-19, -2.08333e-17, 0.960000, 0, -4.80000e-4, -1.04167e-20 |
| -Fz | 1.13687e-13, -2.83762e-10, 3.00000e7 | -1.67895e-13, 4.05247e-13, 10000.0, 0, -3.00000e7, 1.25331e-10 | -7.12077e-19, 2.08333e-17, -0.960000, 0, 4.80000e-4, 1.04167e-20 |
| +Mx | 0, 0, 0 | 0, 0, 0, -1000000, 0, 0 | 0, 0, 0, 8.00000e-9, 0, 0 |
| -Mx | 0, 0, 0 | 0, 0, 0, 1000000, 0, 0 | 0, 0, 0, -8.00000e-9, 0, 0 |
| +My | -2.84217e-13, 1.01863e-10, 1.00000e7 | 1.89272e-12, -1.62249e-13, 1.01415e-7, 0, -1.00000e7, -1.14802e-10 | -4.74718e-19, 1.04167e-17, -0.480000, 0, 3.20000e-4, 6.94444e-21 |
| -My | 2.84217e-13, -1.01863e-10, -1.00000e7 | -1.89272e-12, 1.62249e-13, -1.01415e-7, 0, 1.00000e7, 1.14802e-10 | 4.74718e-19, -1.04167e-17, 0.480000, 0, -3.20000e-4, -6.94444e-21 |
| +Mz | 2.16005e-12, 1.00000e7, -3.56522e-10 | -1.27140e-12, -3.53307e-8, -7.69557e-13, 0, 4.49022e-10, -1.00000e7 | 2.07218e-18, 1.33333, -1.04167e-17, 0, 6.94444e-21, 8.88889e-4 |
| -Mz | -2.16005e-12, -1.00000e7, 3.56522e-10 | 1.27140e-12, 3.53307e-8, 7.69557e-13, 0, -4.49022e-10, 1.00000e7 | -2.07218e-18, -1.33333, 1.04167e-17, 0, -6.94444e-21, -8.88889e-4 |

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

- `axes-pXv001sFz`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pXv010nFz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pYv00m1sFz`: exit 0, 0.34 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pYv001nFz`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv100sFx`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv100sFz`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv010nFy`: exit 0, 0.34 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv010nFz`: exit 0, 1.35 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-122v21m2sFz`: exit 0, 0.86 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-122v001nFz`: exit 0, 0.65 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-05-xz`: exit 0, 0.33 s
- `frame-yz-sym`: exit 0, 0.32 s
- `frame-yz-nonsym`: exit 0, 0.33 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| axes +X, v = 0 0 1 (symmetric), Fz: tip displacement, relative error (suanPan 7.12077e-19, -2.08333e-17, 0.960000, 0, -4.80000e-4, -1.04167e-20; theory 0, 0, 0.960000, 0, -4.80000e-4, 0) | 1.00255e-12 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 0 1 (symmetric), Fz: tip rotation, relative error | 6.79433e-13 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 1 0 (not symmetric), Fz: tip displacement, relative error (suanPan 3.10827e-18, 2.08333e-17, 2.66667, 0, -0.00133333, 1.04167e-20; theory 0, 0, 2.66667, 0, -0.00133333, 0) | 3.38563e-13 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 1 0 (not symmetric), Fz: tip rotation, relative error | 2.26869e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 -1 (symmetric), Fz: tip displacement, relative error (suanPan 2.08333e-17, -7.12077e-19, 0.960000, 4.80000e-4, 0, -1.04167e-20; theory 0, 0, 0.960000, 4.80000e-4, 0, 0) | 1.01458e-12 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 -1 (symmetric), Fz: tip rotation, relative error | 6.90388e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 1 (not symmetric), Fz: tip displacement, relative error (suanPan -2.08333e-17, -7.12077e-19, 0.960000, -4.80000e-4, 0, -1.04167e-20; theory 0, 0, 0.960000, 4.80000e-4, 0, 0) | 1.01458e-12 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 1 (not symmetric), Fz: tip rotation, relative error | 2.00000 | 0 | +200.000% | 0.500% | differs (finding) |
| axes +Z, v = 1 0 0 (symmetric), Fx: tip displacement, relative error (suanPan 0.960000, 2.08333e-17, 7.12077e-19, -1.04167e-20, 4.80000e-4, 0; theory 0.960000, 0, 0, 0, 4.80000e-4, 0) | 9.63465e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fx: tip rotation, relative error | 6.45665e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fz: tip displacement, relative error (suanPan 7.12077e-19, -3.10827e-18, 0.00666667, 2.07218e-21, 4.74718e-22, 0; theory 0, 0, 0.00666667, 0, 0, 0) | 4.78319e-16 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fz: tip rotation, relative error | 9.56638e-16 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 0 1 0 (not symmetric), Fy: tip displacement, relative error (suanPan 7.12077e-19, 0.00666667, 3.10827e-18, 2.07218e-21, 0, -4.74718e-22; theory 0, 0.960000, 0, -4.80000e-4, 0, 0) | 0.993056 | 0 | +99.306% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fy: tip rotation, relative error | 1.00000 | 0 | +100.000% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fz: tip displacement, relative error (suanPan -2.08333e-17, 3.10827e-18, 2.66667, 0.00133333, 0, 1.04167e-20; theory 0, 0, 0.00666667, 0, 0, 0) | 399.000 | 0 | +39900.000% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fz: tip rotation, relative error | 600.000 | 0 | +60000.000% | 0.500% | differs (finding) |
| axes 1 2 2, v = 2 1 -2 (symmetric), Fz: tip displacement, relative error (suanPan 0.167407, -0.802963, 0.725926, 5.09630e-4, -6.51852e-5, -1.89630e-4; theory 0.167407, -0.802963, 0.725926, 5.09630e-4, -6.51852e-5, -1.89630e-4) | 1.99537e-11 | 0 | +0.000% | 0.500% | pass |
| axes 1 2 2, v = 2 1 -2 (symmetric), Fz: tip rotation, relative error | 1.85611e-11 | 0 | +0.000% | 0.500% | pass |
| axes 1 2 2, v = 0 0 1 (not symmetric), Fz: tip displacement, relative error (suanPan -0.583697, -0.709333, 1.48207, -7.68545e-4, -1.60000e-4, -3.79259e-4; theory -0.211852, -0.423704, 0.536296, 3.20000e-4, -1.60000e-4, 0) | 1.47526 | 0 | +147.526% | 0.500% | differs (finding) |
| axes 1 2 2, v = 0 0 1 (not symmetric), Fz: tip rotation, relative error | 3.22196 | 0 | +322.196% | 0.500% | differs (finding) |
| frame-yz-sym (beam v = 0 0 -1): sway along Y, mm (ref-05: along X) (against ref-05 in the XZ plane) | 0.554719 | 0.554719 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|M\| at the base y = 0, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.79741e7 | 1.79741e7 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|M\| at the base y = 6000, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.76165e7 | 1.76165e7 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): vertical reaction at the base y = 0, N (RF3) (against ref-05 in the XZ plane) | -4068.23 | -4068.23 | +0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): vertical reaction at the base y = 6000, N (RF3) (against ref-05 in the XZ plane) | 4068.23 | 4068.23 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|N\| of the beam (S[0] of element 9; ref-05: \|horizontal reaction\| at node 6), N (against ref-05 in the XZ plane) | 9915.20 | 9915.20 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): sway along Y, mm (ref-05: along X) (against ref-05 in the XZ plane) | 0.554719 | 0.554719 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): \|M\| at the base y = 0, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.79741e7 | 1.79741e7 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): \|M\| at the base y = 6000, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.76165e7 | 1.76165e7 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): vertical reaction at the base y = 0, N (RF3) (against ref-05 in the XZ plane) | 4068.23 | -4068.23 | +200.000% | 0.001% | differs (finding) |
| frame-yz-nonsym (beam v = 0 0 1): vertical reaction at the base y = 6000, N (RF3) (against ref-05 in the XZ plane) | -4068.23 | 4068.23 | -200.000% | 0.001% | differs (finding) |
| frame-yz-nonsym (beam v = 0 0 1): \|N\| of the beam (S[0] of element 9; ref-05: \|horizontal reaction\| at node 6), N (against ref-05 in the XZ plane) | 9915.20 | 9915.20 | -0.000% | 0.001% | pass |

## 4. Springs: Joint, Spring01, Spring02

- `springs-joint`: exit 0, 0.33 s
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
| ref-06 spring force along X, N | 40000.0 | 40000.0 | +0.000% | 0.500% | pass |
| ref-06 axial spring force, N | 400000 | 400000 | -0.000% | 0.500% | pass |

Spring01 and Spring02 along X between node 1 (fixed) and node 2, k = 1000, 1000 N on node 2:

- `spring01-x`: exit 0, 0.32 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring01-y`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. / [ERROR] Newton.cpp:101 ~> Error code 1 received.`
- `spring01-z`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring02-x`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring02-y`: exit 0, 0.31 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. / [ERROR] Newton.cpp:101 ~> Error code 1 received.`
- `spring02-z`: exit 0, 0.31 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| element | load along | exit | U of node 2 | log |
| --- | --- | --- | --- | --- |
| Spring01 | X | 0 | 1.00000, 0 | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring01 | Y | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. |
| Spring01 | Z | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring02 | X | 0 | 1000000, 0 | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring02 | Y | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. |
| Spring02 | Z | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |

## 5. Rigid link of a separate pile cap (ref-09: mpc; ref-09-stiff: stiff B31) and a B31 column on an S4 raft

- `ref-09`: exit 0, 0.33 s
- `ref-09-stiff`: exit 0, 0.33 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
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
| ref-09 pile 11: \|u - (u_node + theta x r)\|, mm | 8.75095e-10 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 12: \|u - (u_node + theta x r)\|, mm | 1.37990e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 13: \|u - (u_node + theta x r)\|, mm | 1.33842e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 14: \|u - (u_node + theta x r)\|, mm | 1.94016e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09-stiff settlement of the node, mm (-U3) | 2.00012 | 2.00000 | +0.006% | 0.500% | pass |
| ref-09-stiff \|rotation\| of the node, rad (UR1) | 8.88944e-4 | 8.88889e-4 | +0.006% | 0.500% | pass |
| ref-09-stiff node displacement along X, mm (U1) | 1.00001 | 1.00000 | +0.001% | 0.500% | pass |
| ref-09-stiff axial force of pile 11 (y = 750), N | 266667 | 266667 | -0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 11, N | 20000.0 | 20000.0 | -0.000% | 0.500% | pass |
| ref-09-stiff axial force of pile 12 (y = 750), N | 266667 | 266667 | -0.000% | 0.500% | pass |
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
| raft: spring force on the other side, N | 108333 | 108333 | +0.000% | 0.500% | pass |
| raft: sum of the four spring forces, N | 500000 | 500000 | +0.000% | 0.500% | pass |

## 6-7. ModalRecorder, ModalForceRecorder and HDF5 (ref-11, ref-12, ref-09-stiff-modal)

Readers: hdf5-pure 0.48.0.

- 4.3: the `Modal` and `ModalForce` recorder lines are left out of the models
- `ref-11`: exit 0, 0.32 s
  - `ref-11`: no `R1-Modal.h5`
  - `ref-11`: no `R2-ModalForce.h5`
- `ref-12`: exit 139, 3.47 s
  - `ref-12`: no `R1-Modal.h5`
  - `ref-12`: no `R2-ModalForce.h5`
  - `ref-12`: no `Eigenvalue.h5`
- `ref-12-truss`: exit 0, 0.41 s
  - `ref-12-truss`: no `R1-Modal.h5`
  - `ref-12-truss`: no `R2-ModalForce.h5`
- `ref-12-single`: exit 0, 0.32 s
  - `ref-12-single`: no `R1-Modal.h5`
  - `ref-12-single`: no `R2-ModalForce.h5`
- `ref-09-stiff-modal`: exit 0, 0.32 s
  - `ref-09-stiff-modal`: no `R1-Modal.h5`
  - `ref-09-stiff-modal`: no `R2-ModalForce.h5`

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-11 f1 from Eigenvalue.h5, Hz | 6.89161 | 6.89161 | -0.000% | 1.000% | pass |
| ref-11 f2 from Eigenvalue.h5, Hz | 11.4860 | 11.4860 | +0.000% | 1.000% | pass |
| ref-11 f3 from Eigenvalue.h5, Hz | 137.832 | 137.832 | -0.000% | 1.000% | pass |
| ref-12 f1 from log, Hz | none | 5.24604 | - | 1.000% | differs (finding) |
| ref-12 f2 from log, Hz | none | 13.7343 | - | 1.000% | differs (finding) |
| ref-12-truss f1 from Eigenvalue.h5, Hz | 5.24604 | 5.24604 | -0.000% | 1.000% | pass |
| ref-12-truss f2 from Eigenvalue.h5, Hz | 13.7343 | 13.7343 | +0.000% | 1.000% | pass |
| ref-12-single f1 from Eigenvalue.h5, Hz | 5.24604 | 5.24604 | +0.000% | 1.000% | pass |
| ref-12-single f2 from Eigenvalue.h5, Hz | 13.7343 | 13.7343 | +0.000% | 1.000% | pass |
| ref-09-stiff-modal f1 from Eigenvalue.h5, Hz | 14.2352 | 14.2353 | -0.000% | 1.000% | pass |
| ref-09-stiff-modal f2 from Eigenvalue.h5, Hz | 14.2352 | 14.2353 | -0.000% | 1.000% | pass |
| ref-09-stiff-modal f3 from Eigenvalue.h5, Hz | 31.8304 | 31.8310 | -0.002% | 1.000% | pass |

## 8. Repeatability: the same model twice, recorder files compared byte by byte

- `repeat-ref-02-m0-a`: exit 0, 0.32 s
- `repeat-ref-02-m0-b`: exit 0, 0.33 s
- `repeat-ref-02-m1-a`: exit 0, 0.30 s
- `repeat-ref-02-m1-b`: exit 0, 0.30 s
- `repeat-ref-02-m2-a`: exit 0, 0.30 s
- `repeat-ref-02-m2-b`: exit 0, 0.30 s
- `repeat-ref-02-m3-a`: exit 0, 0.30 s
- `repeat-ref-02-m3-b`: exit 0, 0.30 s
- `repeat-ref-05-m0-a`: exit 0, 0.33 s
- `repeat-ref-05-m0-b`: exit 0, 0.33 s
- `repeat-ref-05-m1-a`: exit 0, 0.30 s
- `repeat-ref-05-m1-b`: exit 0, 0.29 s
- `repeat-ref-05-m2-a`: exit 0, 0.30 s
- `repeat-ref-05-m2-b`: exit 0, 0.30 s
- `repeat-ref-05-m3-a`: exit 0, 0.30 s
- `repeat-ref-05-m3-b`: exit 0, 0.30 s
- `repeat-raft-column-m0-a`: exit 0, 0.34 s
- `repeat-raft-column-m0-b`: exit 0, 0.33 s
- `repeat-raft-column-m1-a`: exit 0, 0.30 s
- `repeat-raft-column-m1-b`: exit 0, 0.30 s
- `repeat-raft-column-m2-a`: exit 0, 0.30 s
- `repeat-raft-column-m2-b`: exit 0, 0.32 s
- `repeat-raft-column-m3-a`: exit 0, 0.30 s
- `repeat-raft-column-m3-b`: exit 0, 0.31 s

| model | mode | two runs identical | first differing file | time 1, s | time 2, s | same as default |
| --- | --- | --- | --- | --- | --- | --- |
| ref-02 | default | yes | - | 0.324 | 0.332 | - |
| ref-02 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.297 | 0.297 | yes |
| ref-02 | same + set num_threads 1 | yes | - | 0.299 | 0.295 | yes |
| ref-02 | same + taskset -c 0 | yes | - | 0.303 | 0.297 | yes |
| ref-05 | default | yes | - | 0.329 | 0.334 | - |
| ref-05 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.295 | 0.294 | yes |
| ref-05 | same + set num_threads 1 | yes | - | 0.295 | 0.300 | yes |
| ref-05 | same + taskset -c 0 | yes | - | 0.295 | 0.296 | yes |
| raft-column | default | yes | - | 0.336 | 0.331 | - |
| raft-column | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.301 | 0.300 | yes |
| raft-column | same + set num_threads 1 | yes | - | 0.302 | 0.315 | yes |
| raft-column | same + taskset -c 0 | yes | - | 0.300 | 0.306 | yes |

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-02: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |
| ref-05: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |

## Acceptance checks

All 110 acceptance checks pass.

# suanPan `01880e6`: `/home/runner/work/_temp/suanPan-01880e6-linux-amd64/suanPan`

## 2. ref-01 and ref-02 against hand formulas (plus ref-05)

- `ref-01`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-log`: exit 0, 0.01 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-np`: exit 0, 0.01 s
- `ref-02-log`: exit 0, 0.02 s
- `ref-02-np`: exit 0, 0.02 s
- `ref-02`: exit 0, 0.02 s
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
| ref-01 \|M\| at x = 2250 mm, N*mm (S[2]) | 7500000 | 7500000 | -0.000% | 0.500% | pass |
| ref-01 \|M\| at x = 3000 mm, N*mm (S[2]) | 0 | 0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 1, N (B31 records no shear) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 2, N (B31 records no shear) | 10000.00 | 10000.0 | -0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 3, N (B31 records no shear) | 10000.0 | 10000.0 | +0.000% | 0.500% | pass |
| ref-01 shear from the moment slope, element 4, N (B31 records no shear) | 10000.00 | 10000.0 | -0.000% | 0.500% | pass |
| ref-01: `-nu -nc -np` gives the same recorder files as `-nu -nc` (identical) | 0 | 0 | +0.000% | 0.000% | pass |
| ref-02: `-nu -nc -np` gives the same recorder files as `-nu -nc` (identical) | 0 | 0 | +0.000% | 0.000% | pass |
| ref-02 mid-span deflection, mm (-U3 of node 9) | 1.79437 | 1.80000 | -0.313% | 0.500% | pass |
| ref-02 reaction at node 1, N (RF3 minus the load at the node) (RF3 itself 28125.0) | 30000.0 | 30000.0 | -0.000% | 0.500% | pass |
| ref-02 reaction at node 17, N (RF3 minus the load at the node) (RF3 itself 28125.0) | 30000.0 | 30000.0 | -0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 0 mm, N*mm (S[2]) | 0 | 0 | +0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 1500 mm, N*mm (S[2]) | 3.37500e7 | 3.37500e7 | -0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 3000 mm, N*mm (S[2]) | 4.50000e7 | 4.50000e7 | -0.000% | 0.500% | pass |
| ref-02 \|M\| at x = 4500 mm, N*mm (S[2]) | 3.37500e7 | 3.37500e7 | -0.000% | 0.500% | pass |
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
| +Fx | 10000.0, -4.63842e-11, 1.54614e-11 | -10000.0, 0, 0, 0, -1.54614e-11, 4.63842e-11 | 0.00666667, 3.10827e-18, 7.12077e-19, 0, -4.74718e-22, 2.07218e-21 |
| -Fx | -10000.0, 4.63842e-11, -1.54614e-11 | 10000.0, 0, 0, 0, 1.54614e-11, -4.63842e-11 | -0.00666667, -3.10827e-18, -7.12077e-19, 0, 4.74718e-22, -2.07218e-21 |
| +Fy | -1.81899e-12, 3.00000e7, 5.82077e-11 | 2.23710e-13, -10000.0, -5.12611e-13, 0, 3.02693e-10, -3.00000e7 | 3.10827e-18, 2.66667, -2.08333e-17, 0, 1.04167e-20, 0.00133333 |
| -Fy | 1.81899e-12, -3.00000e7, -5.82077e-11 | -2.23710e-13, 10000.0, 5.12611e-13, 0, -3.02693e-10, 3.00000e7 | -3.10827e-18, -2.66667, 2.08333e-17, 0, -1.04167e-20, -0.00133333 |
| +Fz | -3.97904e-12, 1.89175e-10, -3.00000e7 | 1.10058e-13, -4.63741e-14, -10000.0, 0, 3.00000e7, 6.30712e-12 | 7.12077e-19, -2.08333e-17, 0.960000, 0, -4.80000e-4, -1.04167e-20 |
| -Fz | 3.97904e-12, -1.89175e-10, 3.00000e7 | -1.10058e-13, 4.63741e-14, 10000.0, 0, -3.00000e7, -6.30712e-12 | -7.12077e-19, 2.08333e-17, -0.960000, 0, 4.80000e-4, 1.04167e-20 |
| +Mx | 0, 0, 0 | 0, 0, 0, -1000000, 0, 0 | 0, 0, 0, 8.00000e-9, 0, 0 |
| -Mx | 0, 0, 0 | 0, 0, 0, 1000000, 0, 0 | 0, 0, 0, -8.00000e-9, 0, 0 |
| +My | -6.25278e-13, 4.36557e-11, 1.00000e7 | 9.25260e-14, -1.64996e-13, 9.98899e-8, 0, -1.00000e7, -7.92144e-11 | -4.74718e-19, 1.04167e-17, -0.480000, 0, 3.20000e-4, 6.94444e-21 |
| -My | 6.25278e-13, -4.36557e-11, -1.00000e7 | -9.25260e-14, 1.64996e-13, -9.98899e-8, 0, 1.00000e7, 7.92144e-11 | 4.74718e-19, -1.04167e-17, 0.480000, 0, -3.20000e-4, -6.94444e-21 |
| +Mz | 8.52651e-13, 1.00000e7, -1.23691e-10 | 2.53499e-12, -3.59366e-8, -3.10266e-13, 0, -3.13597e-11, -1.00000e7 | 2.07218e-18, 1.33333, -1.04167e-17, 0, 6.94444e-21, 8.88889e-4 |
| -Mz | -8.52651e-13, -1.00000e7, 1.23691e-10 | -2.53499e-12, 3.59366e-8, 3.10266e-13, 0, 3.13597e-11, 1.00000e7 | -2.07218e-18, -1.33333, 1.04167e-17, 0, -6.94444e-21, -8.88889e-4 |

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
| axes +X, v = 0 0 1 (symmetric), Fz: tip displacement, relative error (suanPan 7.12077e-19, -2.08333e-17, 0.960000, 0, -4.80000e-4, -1.04167e-20; theory 0, 0, 0.960000, 0, -4.80000e-4, 0) | 9.10499e-13 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 0 1 (symmetric), Fz: tip rotation, relative error | 5.95408e-13 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 1 0 (not symmetric), Fz: tip displacement, relative error (suanPan 3.10827e-18, 2.08333e-17, 2.66667, 0, -0.00133333, 1.04167e-20; theory 0, 0, 2.66667, 0, -0.00133333, 0) | 3.27238e-13 | 0 | +0.000% | 0.500% | pass |
| axes +X, v = 0 1 0 (not symmetric), Fz: tip rotation, relative error | 2.15160e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 -1 (symmetric), Fz: tip displacement, relative error (suanPan 2.08333e-17, -7.12077e-19, 0.960000, 4.80000e-4, 0, -1.04167e-20; theory 0, 0, 0.960000, 4.80000e-4, 0, 0) | 9.10499e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 -1 (symmetric), Fz: tip rotation, relative error | 5.95408e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 1 (not symmetric), Fz: tip displacement, relative error (suanPan -2.08333e-17, -7.12077e-19, 0.960000, -4.80000e-4, 0, -1.04167e-20; theory 0, 0, 0.960000, 4.80000e-4, 0, 0) | 9.10499e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 1 (not symmetric), Fz: tip rotation, relative error | 2.00000 | 0 | +200.000% | 0.500% | differs (finding) |
| axes +Z, v = 1 0 0 (symmetric), Fx: tip displacement, relative error (suanPan 0.960000, 2.08333e-17, 7.12077e-19, -1.04167e-20, 4.80000e-4, 0; theory 0.960000, 0, 0, 0, 4.80000e-4, 0) | 9.10499e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fx: tip rotation, relative error | 5.97441e-13 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fz: tip displacement, relative error (suanPan 7.12077e-19, -3.10827e-18, 0.00666667, 2.07218e-21, 4.74718e-22, 0; theory 0, 0, 0.00666667, 0, 0, 0) | 4.78319e-16 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0 (symmetric), Fz: tip rotation, relative error | 9.56638e-16 | 0 | +0.000% | 0.500% | pass |
| axes +Z, v = 0 1 0 (not symmetric), Fy: tip displacement, relative error (suanPan 7.12077e-19, 0.00666667, 3.10827e-18, 2.07218e-21, 0, -4.74718e-22; theory 0, 0.960000, 0, -4.80000e-4, 0, 0) | 0.993056 | 0 | +99.306% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fy: tip rotation, relative error | 1.00000 | 0 | +100.000% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fz: tip displacement, relative error (suanPan -2.08333e-17, 3.10827e-18, 2.66667, 0.00133333, 0, 1.04167e-20; theory 0, 0, 0.00666667, 0, 0, 0) | 399.000 | 0 | +39900.000% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0 (not symmetric), Fz: tip rotation, relative error | 600.000 | 0 | +60000.000% | 0.500% | differs (finding) |
| axes 1 2 2, v = 2 1 -2 (symmetric), Fz: tip displacement, relative error (suanPan 0.167407, -0.802963, 0.725926, 5.09630e-4, -6.51852e-5, -1.89630e-4; theory 0.167407, -0.802963, 0.725926, 5.09630e-4, -6.51852e-5, -1.89630e-4) | 7.21232e-12 | 0 | +0.000% | 0.500% | pass |
| axes 1 2 2, v = 2 1 -2 (symmetric), Fz: tip rotation, relative error | 1.00468e-11 | 0 | +0.000% | 0.500% | pass |
| axes 1 2 2, v = 0 0 1 (not symmetric), Fz: tip displacement, relative error (suanPan -0.583697, -0.709333, 1.48207, -7.68545e-4, -1.60000e-4, -3.79259e-4; theory -0.211852, -0.423704, 0.536296, 3.20000e-4, -1.60000e-4, 0) | 1.47526 | 0 | +147.526% | 0.500% | differs (finding) |
| axes 1 2 2, v = 0 0 1 (not symmetric), Fz: tip rotation, relative error | 3.22196 | 0 | +322.196% | 0.500% | differs (finding) |
| frame-yz-sym (beam v = 0 0 -1): sway along Y, mm (ref-05: along X) (against ref-05 in the XZ plane) | 0.554719 | 0.554719 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|M\| at the base y = 0, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.79741e7 | 1.79741e7 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|M\| at the base y = 6000, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.76165e7 | 1.76165e7 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): vertical reaction at the base y = 0, N (RF3) (against ref-05 in the XZ plane) | -4068.23 | -4068.23 | +0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): vertical reaction at the base y = 6000, N (RF3) (against ref-05 in the XZ plane) | 4068.23 | 4068.23 | -0.000% | 0.001% | pass |
| frame-yz-sym (beam v = 0 0 -1): \|N\| of the beam (S[0] of element 9; ref-05: \|horizontal reaction\| at node 6), N (against ref-05 in the XZ plane) | 9915.20 | 9915.20 | -0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): sway along Y, mm (ref-05: along X) (against ref-05 in the XZ plane) | 0.554719 | 0.554719 | +0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): \|M\| at the base y = 0, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.79741e7 | 1.79741e7 | +0.000% | 0.001% | pass |
| frame-yz-nonsym (beam v = 0 0 1): \|M\| at the base y = 6000, N*mm (S[1]) (against ref-05 in the XZ plane) | 1.76165e7 | 1.76165e7 | +0.000% | 0.001% | pass |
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
| ref-06 spring force along X, N | 40000.0 | 40000.0 | -0.000% | 0.500% | pass |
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
| ref-09 pile 11: \|u - (u_node + theta x r)\|, mm | 2.59613e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 12: \|u - (u_node + theta x r)\|, mm | 7.24327e-10 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 13: \|u - (u_node + theta x r)\|, mm | 4.28264e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 14: \|u - (u_node + theta x r)\|, mm | 1.18081e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09-stiff settlement of the node, mm (-U3) | 2.00012 | 2.00000 | +0.006% | 0.500% | pass |
| ref-09-stiff \|rotation\| of the node, rad (UR1) | 8.88944e-4 | 8.88889e-4 | +0.006% | 0.500% | pass |
| ref-09-stiff node displacement along X, mm (U1) | 1.00001 | 1.00000 | +0.001% | 0.500% | pass |
| ref-09-stiff axial force of pile 11 (y = 750), N | 266667 | 266667 | +0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 11, N | 20000.0 | 20000.0 | +0.000% | 0.500% | pass |
| ref-09-stiff axial force of pile 12 (y = 750), N | 266667 | 266667 | +0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 12, N | 20000.0 | 20000.0 | +0.000% | 0.500% | pass |
| ref-09-stiff axial force of pile 13 (y = -750), N | 133333 | 133333 | +0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 13, N | 20000.0 | 20000.0 | +0.000% | 0.500% | pass |
| ref-09-stiff axial force of pile 14 (y = -750), N | 133333 | 133333 | -0.000% | 0.500% | pass |
| ref-09-stiff horizontal force of pile 14, N | 20000.0 | 20000.0 | +0.000% | 0.500% | pass |
| ref-09-stiff pile 11: \|u - (u_node + theta x r)\|, mm | 1.65728e-4 | 0 | +0.017% | 1.000% | pass |
| ref-09-stiff pile 12: \|u - (u_node + theta x r)\|, mm | 1.65728e-4 | 0 | +0.017% | 1.000% | pass |
| ref-09-stiff pile 13: \|u - (u_node + theta x r)\|, mm | 8.28641e-5 | 0 | +0.008% | 1.000% | pass |
| ref-09-stiff pile 14: \|u - (u_node + theta x r)\|, mm | 8.28641e-5 | 0 | +0.008% | 1.000% | pass |
| raft: spring force on the more loaded side, N (x = +1500) | 141667 | 141667 | -0.000% | 0.500% | pass |
| raft: spring force on the other side, N | 108333 | 108333 | +0.000% | 0.500% | pass |
| raft: sum of the four spring forces, N | 500000 | 500000 | +0.000% | 0.500% | pass |

## 6-7. ModalRecorder, ModalForceRecorder and HDF5 (ref-11, ref-12, ref-09-stiff-modal)

Readers: hdf5-pure 0.48.0.

- `ref-11`: exit 0, 0.01 s
  - ref-11 mode 1: 4 element datasets in `Mode 1/Elements`, sizes [12, 12, 12, 12]; 5 node datasets
  - ref-11 mode 2: 4 element datasets in `Mode 2/Elements`, sizes [12, 12, 12, 12]; 5 node datasets
  - ref-11 mode 3: 4 element datasets in `Mode 3/Elements`, sizes [12, 12, 12, 12]; 5 node datasets
- `ref-12`: exit signal, 1.49 s
  - `ref-12`: no `R1-Modal.h5`
  - `ref-12`: no `R2-ModalForce.h5`
  - `ref-12`: no `Eigenvalue.h5`
- `ref-12-truss`: exit 0, 0.03 s
- `ref-12-single`: exit 0, 0.02 s
- `ref-09-stiff-modal`: exit 0, 0.02 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-11 f1 from R1-Modal.h5, Hz | 6.89161 | 6.89161 | -0.000% | 1.000% | pass |
| ref-11 f2 from R1-Modal.h5, Hz | 11.4860 | 11.4860 | -0.000% | 1.000% | pass |
| ref-11 f3 from R1-Modal.h5, Hz | 137.832 | 137.832 | +0.000% | 1.000% | pass |
| ref-11: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference | 0 | 0 | +0.000% | 0.000% | pass |
| ref-11: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference (the log prints 5 significant digits) | 3.19991e-6 | 0 | +0.000% | 0.003% | pass |
| ref-11 effective mass share of mode 1 along U1 | 1.000000 | 1.00000 | -0.000% | 1.000% | pass |
| ref-11 effective mass share of mode 2 along U2 | 1.000000 | 1.00000 | -0.000% | 1.000% | pass |
| ref-11 effective mass share of mode 3 along U3 | 1.000000 | 1.00000 | -0.000% | 1.000% | pass |
| ref-11: modes in R2-ModalForce.h5 | 3.00000 | 3.00000 | +0.000% | 0.000% | pass |
| ref-11 mode 1: \|K*phi - omega^2*m*phi\| at node 5, relative | 8.83367e-11 | 0 | +0.000% | 0.000% | pass |
| ref-11 mode 2: \|K*phi - omega^2*m*phi\| at node 5, relative | 1.86616e-10 | 0 | +0.000% | 0.000% | pass |
| ref-11 mode 3: \|K*phi - omega^2*m*phi\| at node 5, relative | 6.60043e-10 | 0 | +0.000% | 0.000% | pass |
| ref-12 f1 from log, Hz | none | 5.24604 | - | 1.000% | differs (finding) |
| ref-12 f2 from log, Hz | none | 13.7343 | - | 1.000% | differs (finding) |
| ref-12-truss f1 from R1-Modal.h5, Hz | 5.24604 | 5.24604 | +0.000% | 1.000% | pass |
| ref-12-truss f2 from R1-Modal.h5, Hz | 13.7343 | 13.7343 | -0.000% | 1.000% | pass |
| ref-12-truss: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference | 0 | 0 | +0.000% | 0.000% | pass |
| ref-12-truss: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference (the log prints 5 significant digits) | 8.69838e-6 | 0 | +0.001% | 0.003% | pass |
| ref-12-truss \|participation factor\| of mode 1, t^0.5 | 6.15537 | 6.15537 | +0.000% | 1.000% | pass |
| ref-12-truss effective mass of mode 1, t | 37.8885 | 37.8885 | +0.000% | 1.000% | pass |
| ref-12-truss \|participation factor\| of mode 2, t^0.5 | 1.45309 | 1.45309 | -0.000% | 1.000% | pass |
| ref-12-truss effective mass of mode 2, t | 2.11146 | 2.11146 | -0.000% | 1.000% | pass |
| ref-12-single f1 from R1-Modal.h5, Hz | 5.24604 | 5.24604 | +0.000% | 1.000% | pass |
| ref-12-single f2 from R1-Modal.h5, Hz | 13.7343 | 13.7343 | -0.000% | 1.000% | pass |
| ref-12-single: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference | 0 | 0 | +0.000% | 0.000% | pass |
| ref-12-single: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference (the log prints 5 significant digits) | 8.69836e-6 | 0 | +0.001% | 0.003% | pass |
| ref-12-single \|participation factor\| of mode 1, t^0.5 | 6.15537 | 6.15537 | +0.000% | 1.000% | pass |
| ref-12-single effective mass of mode 1, t | 37.8885 | 37.8885 | +0.000% | 1.000% | pass |
| ref-12-single \|participation factor\| of mode 2, t^0.5 | 1.45309 | 1.45309 | -0.000% | 1.000% | pass |
| ref-12-single effective mass of mode 2, t | 2.11146 | 2.11146 | -0.000% | 1.000% | pass |
| ref-09-stiff-modal f1 from R1-Modal.h5, Hz | 14.2352 | 14.2353 | -0.000% | 1.000% | pass |
| ref-09-stiff-modal f2 from R1-Modal.h5, Hz | 14.2352 | 14.2353 | -0.000% | 1.000% | pass |
| ref-09-stiff-modal f3 from R1-Modal.h5, Hz | 31.8314 | 31.8310 | +0.001% | 1.000% | pass |
| ref-09-stiff-modal: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference | 0 | 0 | +0.000% | 0.000% | pass |
| ref-09-stiff-modal: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference (the log prints 5 significant digits) | 2.88913e-6 | 0 | +0.000% | 0.003% | pass |

## 8. Repeatability: the same model twice, recorder files compared byte by byte

- `repeat-ref-02-m0-a`: exit 0, 0.02 s
- `repeat-ref-02-m0-b`: exit 0, 0.02 s
- `repeat-ref-02-m1-a`: exit 0, 0.02 s
- `repeat-ref-02-m1-b`: exit 0, 0.02 s
- `repeat-ref-02-m2-a`: exit 0, 0.02 s
- `repeat-ref-02-m2-b`: exit 0, 0.02 s
- `repeat-ref-02-m3-a`: exit 0, 0.02 s
- `repeat-ref-02-m3-b`: exit 0, 0.02 s
- `repeat-ref-05-m0-a`: exit 0, 0.01 s
- `repeat-ref-05-m0-b`: exit 0, 0.01 s
- `repeat-ref-05-m1-a`: exit 0, 0.01 s
- `repeat-ref-05-m1-b`: exit 0, 0.01 s
- `repeat-ref-05-m2-a`: exit 0, 0.01 s
- `repeat-ref-05-m2-b`: exit 0, 0.01 s
- `repeat-ref-05-m3-a`: exit 0, 0.02 s
- `repeat-ref-05-m3-b`: exit 0, 0.01 s
- `repeat-raft-column-m0-a`: exit 0, 0.03 s
- `repeat-raft-column-m0-b`: exit 0, 0.02 s
- `repeat-raft-column-m1-a`: exit 0, 0.02 s
- `repeat-raft-column-m1-b`: exit 0, 0.02 s
- `repeat-raft-column-m2-a`: exit 0, 0.02 s
- `repeat-raft-column-m2-b`: exit 0, 0.02 s
- `repeat-raft-column-m3-a`: exit 0, 0.02 s
- `repeat-raft-column-m3-b`: exit 0, 0.02 s

| model | mode | two runs identical | first differing file | time 1, s | time 2, s | same as default |
| --- | --- | --- | --- | --- | --- | --- |
| ref-02 | default | yes | - | 0.020 | 0.018 | - |
| ref-02 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.019 | 0.017 | yes |
| ref-02 | same + set num_threads 1 | yes | - | 0.018 | 0.018 | yes |
| ref-02 | same + taskset -c 0 | yes | - | 0.020 | 0.019 | yes |
| ref-05 | default | yes | - | 0.014 | 0.013 | - |
| ref-05 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.013 | 0.013 | yes |
| ref-05 | same + set num_threads 1 | yes | - | 0.013 | 0.014 | yes |
| ref-05 | same + taskset -c 0 | yes | - | 0.015 | 0.015 | yes |
| raft-column | default | yes | - | 0.027 | 0.021 | - |
| raft-column | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.017 | 0.017 | yes |
| raft-column | same + set num_threads 1 | yes | - | 0.017 | 0.017 | yes |
| raft-column | same + taskset -c 0 | yes | - | 0.020 | 0.020 | yes |

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-02: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |
| ref-05: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |

## Acceptance checks

All 124 acceptance checks pass.

