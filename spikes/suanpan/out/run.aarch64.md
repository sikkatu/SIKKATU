# S-SUANPAN run on aarch64

- Linux 6.6.118-android15-8-gc4127a25dcf3-ab15863337-4k aarch64
- C library: glibc 2.39
- rustc 1.99.0 (b940084d7 2026-09-28)
- CPUs: 8

## 1. Installations

### 4.3: `/root/.cache/sikkatu/suanpan/4.3-aarch64`

- size of the folder: 60M; binary: 44864185 bytes
- RUNPATH: `/../lib`
- newest glibc symbol version needed: GLIBC_2.39
- `suanPan -v`:

```
[38;2;000;255;127mCopyright (C) 2017-2026 Theodore Chang

[0m[38;2;000;255;127mThis program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

[0m[38;2;000;255;127mThis program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU General Public License for more details.

[0m[38;2;000;255;127mYou should have received a copy of the GNU General Public License along with this program.  If not, see <https://www.gnu.org/licenses/>.


[0m[38;2;000;255;127msuanPan is an open source FEM framework.
[0m[38;2;000;255;127m    The binary (4.3.0) is compiled on Nov  9 2026 with the SSE instruction set.
[0m[38;2;000;255;127m    The source code of suanPan is hosted on GitHub. https://github.com/TLCFEM/suanPan/
[0m[38;2;000;255;127m    The documentation is hosted on GitHub. https://suanpan.tlcfem.top/
[0m[38;2;000;255;127m    The linear algebra support is provided by Armadillo (15.6.2 (Medium Roast Cortado)) with OpenBLAS. https://arma.sourceforge.net/
[0m[38;2;000;255;127m    The 64-bit indexing is used in Armadillo with local static stack array.
[0m[38;2;000;255;127m    The shared-memory parallelism support is implemented via TBB (12200) library. https://github.com/oneapi-src/oneTBB/
[0m[38;2;000;255;127m

[From Wikipedia] Deneb is a blue supergiant star in the constellation of Cygnus. It is the brightest star in the constellation and the 19th brightest in the night sky, with an apparent magnitude slightly varying between +1.21 and +1.29. Deneb is one of the vertices of the asterism known as the Summer Triangle and the "head" of the Northern Cross.
[0m
```

- ldd with LD_LIBRARY_PATH=lib (as `suanPan.sh` runs it): 0 not found
- ldd of the bare binary: 1 not found

```
	linux-vdso.so.1 (0x0000007e8da31000)
	libtbb.so.12 => not found
	libgomp.so.1 => /lib/aarch64-linux-gnu/libgomp.so.1 (0x0000007e8aee0000)
	libgfortran.so.5 => /lib/aarch64-linux-gnu/libgfortran.so.5 (0x0000007e8ad30000)
	libstdc++.so.6 => /lib/aarch64-linux-gnu/libstdc++.so.6 (0x0000007e8aaa0000)
	libm.so.6 => /lib/aarch64-linux-gnu/libm.so.6 (0x0000007e8a9f0000)
	libgcc_s.so.1 => /lib/aarch64-linux-gnu/libgcc_s.so.1 (0x0000007e8a9b0000)
	libc.so.6 => /lib/aarch64-linux-gnu/libc.so.6 (0x0000007e8a7f0000)
	/lib/ld-linux-aarch64.so.1 (0x0000003000000000)
```

### bf64343: `/root/.cache/sikkatu/suanpan/suanPan-bf64343-linux-arm64`

- size of the folder: 50M; binary: 45777185 bytes
- sha256 of the downloaded archive: `bbacbb10ce174ef603cf70df4ed0351a442a00979a96eb70d309bb17e5770825`
- build: suanPan commit bf64343c56d96fed97623fd0880eb67d174075ce;runner ubuntu-24.04-arm, ldd (Ubuntu GLIBC 2.39-0ubuntu8.12) 2.39;build seconds 654;
- RUNPATH: `$ORIGIN`
- newest glibc symbol version needed: GLIBC_2.38
- `suanPan -v`:

```
[38;2;000;255;127mCopyright (C) 2017-2026 Theodore Chang

[0m[38;2;000;255;127mThis program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

[0m[38;2;000;255;127mThis program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU General Public License for more details.

[0m[38;2;000;255;127mYou should have received a copy of the GNU General Public License along with this program.  If not, see <https://www.gnu.org/licenses/>.


[0m[38;2;000;255;127msuanPan is an open source FEM framework.
[0m[38;2;000;255;127m    The binary (4.3.1) is compiled on Dec 10 2026 with the SSE instruction set.
[0m[38;2;000;255;127m    The source code of suanPan is hosted on GitHub. https://github.com/TLCFEM/suanPan/
[0m[38;2;000;255;127m    The documentation is hosted on GitHub. https://suanpan.tlcfem.top/
[0m[38;2;000;255;127m    The linear algebra support is provided by Armadillo (15.8.0 (Medium Roast Chill)) with OpenBLAS. https://arma.sourceforge.net/
[0m[38;2;000;255;127m    The 64-bit indexing is used in Armadillo with local static stack array.
[0m[38;2;000;255;127m    The shared-memory parallelism support is implemented via TBB (12200) library. https://github.com/oneapi-src/oneTBB/
[0m[38;2;000;255;127m

[From Wikipedia] Deneb is a blue supergiant star in the constellation of Cygnus. It is the brightest star in the constellation and the 19th brightest in the night sky, with an apparent magnitude slightly varying between +1.21 and +1.29. Deneb is one of the vertices of the asterism known as the Summer Triangle and the "head" of the Northern Cross.
[0m
```

- ldd of the bare binary: 0 not found

```
	linux-vdso.so.1 (0x0000007fa5bbd000)
	libtbb.so.12 => /root/.cache/sikkatu/suanpan/suanPan-bf64343-linux-arm64/libtbb.so.12 (0x0000007fa2f90000)
	libgomp.so.1 => /root/.cache/sikkatu/suanpan/suanPan-bf64343-linux-arm64/libgomp.so.1 (0x0000007fa2f00000)
	libgfortran.so.5 => /root/.cache/sikkatu/suanpan/suanPan-bf64343-linux-arm64/libgfortran.so.5 (0x0000007fa2d40000)
	libstdc++.so.6 => /root/.cache/sikkatu/suanpan/suanPan-bf64343-linux-arm64/libstdc++.so.6 (0x0000007fa2a50000)
	libm.so.6 => /lib/aarch64-linux-gnu/libm.so.6 (0x0000007fa29a0000)
	libgcc_s.so.1 => /root/.cache/sikkatu/suanpan/suanPan-bf64343-linux-arm64/libgcc_s.so.1 (0x0000007fa2950000)
	libc.so.6 => /lib/aarch64-linux-gnu/libc.so.6 (0x0000007fa2790000)
	/lib/ld-linux-aarch64.so.1 (0x0000003000000000)
```

Probe built without `--features metno` (no libhdf5 here): HDF5 read by hdf5-pure only.

# suanPan `4.3`: `/root/.cache/sikkatu/suanpan/4.3-aarch64/suanPan.sh`

## 2. ref-01 and ref-02 against hand formulas (plus ref-05)

- `ref-01`: exit 0, 0.40 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-log`: exit 0, 0.44 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-np`: exit 0, 0.43 s
- `ref-02-log`: exit 0, 0.47 s
- `ref-02-np`: exit 0, 0.43 s
- `ref-02`: exit 0, 0.47 s
- `ref-02-n4`: exit 0, 0.44 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-02-cons`: exit 0, 0.44 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-05`: exit 0, 0.46 s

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

- `sign-+Fx`: exit 0, 0.43 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fx`: exit 0, 0.47 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Fy`: exit 0, 0.42 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fy`: exit 0, 0.43 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Fz`: exit 0, 0.45 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fz`: exit 0, 0.43 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Mx`: exit 0, 0.44 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Mx`: exit 0, 0.60 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+My`: exit 0, 0.76 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--My`: exit 0, 0.66 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Mz`: exit 0, 0.61 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Mz`: exit 0, 0.76 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| load at the tip | S at x = 0: S[0], S[1], S[2] | RF of node 1 (U1..UR3) | U of node 5 (U1..UR3) |
| --- | --- | --- | --- |
| +Fx | 10000.0, -4.63842e-11, -1.33475e-11 | -10000.0, 0, 2.15412e-30, 0, 1.33475e-11, 4.63842e-11 | 0.00666667, 3.10827e-18, 7.12077e-19, 0, -4.74718e-22, 2.07218e-21 |
| -Fx | -10000.0, 4.63842e-11, 1.33475e-11 | 10000.0, 0, -2.15412e-30, 0, -1.33475e-11, -4.63842e-11 | -0.00666667, -3.10827e-18, -7.12077e-19, 0, 4.74718e-22, -2.07218e-21 |
| +Fy | -1.79625e-11, 3.00000e7, 3.52429e-10 | -1.22245e-11, -10000.0, 2.25797e-14, 0, 1.90466e-10, -3.00000e7 | 3.10827e-18, 2.66667, -1.90972e-17, 0, 9.54861e-21, 0.00133333 |
| -Fy | 1.79625e-11, -3.00000e7, -3.52429e-10 | 1.22245e-11, 10000.0, -2.25797e-14, 0, -1.90466e-10, 3.00000e7 | -3.10827e-18, -2.66667, 1.90972e-17, 0, -9.54861e-21, -0.00133333 |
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

Axes: cantilevers of section B along X, Y and Z, 10 kN at the tip; the tip displacement against L/(E*A) or L^3/(3*E*I_y), I_y = 3.125e9:

- `axes-pXv001Fz`: exit 0, 0.61 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pYv001Fz`: exit 0, 0.74 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv100Fx`: exit 0, 0.63 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv100Fz`: exit 0, 0.57 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv010Fy`: exit 0, 0.63 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv010Fz`: exit 0, 0.64 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| axes +X, v = 0 0 1, Fz: tip displacement, mm (all six: 7.12077e-19, -1.90972e-17, 0.960000, 0, -4.80000e-4, -9.54861e-21) | 0.960000 | 0.960000 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 1, Fz: tip displacement, mm (all six: -1.90972e-17, -7.12077e-19, 0.960000, -4.80000e-4, 0, -9.54861e-21) | 0.960000 | 0.960000 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0, Fx: tip displacement, mm (all six: 0.960000, 1.90972e-17, 7.12077e-19, -9.54861e-21, 4.80000e-4, 0) | 0.960000 | 0.960000 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0, Fz: tip displacement, mm (all six: 7.12077e-19, -3.10827e-18, 0.00666667, 2.07218e-21, 4.74718e-22, 0) | 0.00666667 | 0.00666667 | +0.000% | 0.500% | pass |
| axes +Z, v = 0 1 0, Fy: tip displacement, mm (all six: 7.12077e-19, 0.00666667, 3.10827e-18, 2.07218e-21, 0, -4.74718e-22) | 0.00666667 | 0.960000 | -99.306% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0, Fz: tip displacement, mm (all six: -1.90972e-17, 3.10827e-18, 2.66667, 0.00133333, 0, 9.54861e-21) | 2.66667 | 0.00666667 | +39900.000% | 0.500% | differs (finding) |

## 4. Springs: Joint, Spring01, Spring02

- `springs-joint`: exit 0, 0.60 s
- `ref-06`: exit 0, 0.72 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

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

- `spring01-x`: exit 0, 0.76 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring01-y`: exit 0, 0.61 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. / [ERROR] Newton.cpp:101 ~> Error code 1 received.`
- `spring01-z`: exit 0, 0.61 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring02-x`: exit 0, 0.59 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring02-y`: exit 0, 0.73 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. / [ERROR] Newton.cpp:101 ~> Error code 1 received.`
- `spring02-z`: exit 0, 0.63 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| element | load along | exit | U of node 2 | log |
| --- | --- | --- | --- | --- |
| Spring01 | X | 0 | 1.00000, 0 | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring01 | Y | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. |
| Spring01 | Z | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring02 | X | 0 | 1000000, 0 | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring02 | Y | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. |
| Spring02 | Z | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |

## 5. Rigid link of a separate pile cap (ref-09) and a B31 column on an S4 raft

- `ref-09`: exit 0, 0.64 s
- `raft-column`: exit 0, 0.65 s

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
| ref-09 pile 11: \|u - (u_node + theta x r)\|, mm | 1.32253e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 12: \|u - (u_node + theta x r)\|, mm | 2.35237e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 13: \|u - (u_node + theta x r)\|, mm | 1.62843e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 14: \|u - (u_node + theta x r)\|, mm | 1.36610e-9 | 0 | +0.000% | 0.000% | pass |
| raft: spring force on the more loaded side, N (x = +1500) | 141667 | 141667 | -0.000% | 0.500% | pass |
| raft: spring force on the other side, N | 108333 | 108333 | -0.000% | 0.500% | pass |
| raft: sum of the four spring forces, N | 500000 | 500000 | -0.000% | 0.500% | pass |

## 6-7. ModalRecorder, ModalForceRecorder and HDF5 (ref-11, ref-12)

Readers: hdf5-pure 0.48.0.

- 4.3: the `Modal` and `ModalForce` recorder lines are left out of the models
- `ref-11`: exit 0, 0.58 s
  - `ref-11`: no `R1-Modal.h5`
  - `ref-11`: no `R2-ModalForce.h5`
- `ref-12`: exit 139, 0.62 s
  - `ref-12`: no `R1-Modal.h5`
  - `ref-12`: no `R2-ModalForce.h5`
  - `ref-12`: no `Eigenvalue.h5`
- `ref-12-truss`: exit 0, 0.64 s
  - `ref-12-truss`: no `R1-Modal.h5`
  - `ref-12-truss`: no `R2-ModalForce.h5`
- `ref-12-single`: exit 0, 0.62 s
  - `ref-12-single`: no `R1-Modal.h5`
  - `ref-12-single`: no `R2-ModalForce.h5`

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-11 f1 from Eigenvalue.h5, Hz | 6.89161 | 6.89161 | +0.000% | 1.000% | pass |
| ref-11 f2 from Eigenvalue.h5, Hz | 11.4860 | 11.4860 | +0.000% | 1.000% | pass |
| ref-11 f3 from Eigenvalue.h5, Hz | 137.832 | 137.832 | -0.000% | 1.000% | pass |
| ref-12 f1 from log, Hz | none | 5.24604 | - | 1.000% | differs (finding) |
| ref-12 f2 from log, Hz | none | 13.7343 | - | 1.000% | differs (finding) |
| ref-12-truss f1 from Eigenvalue.h5, Hz | 5.24604 | 5.24604 | -0.000% | 1.000% | pass |
| ref-12-truss f2 from Eigenvalue.h5, Hz | 13.7343 | 13.7343 | -0.000% | 1.000% | pass |
| ref-12-single f1 from Eigenvalue.h5, Hz | 5.24604 | 5.24604 | -0.000% | 1.000% | pass |
| ref-12-single f2 from Eigenvalue.h5, Hz | 13.7343 | 13.7343 | -0.000% | 1.000% | pass |

## 8. Repeatability: the same model twice, recorder files compared byte by byte

- `repeat-ref-02-m0-a`: exit 0, 0.60 s
- `repeat-ref-02-m0-b`: exit 0, 0.65 s
- `repeat-ref-02-m1-a`: exit 0, 0.86 s
- `repeat-ref-02-m1-b`: exit 0, 0.85 s
- `repeat-ref-02-m2-a`: exit 0, 0.85 s
- `repeat-ref-02-m2-b`: exit 0, 0.85 s
- `repeat-ref-02-m3-a`: exit 0, 0.87 s
- `repeat-ref-02-m3-b`: exit 0, 0.88 s
- `repeat-ref-05-m0-a`: exit 0, 0.72 s
- `repeat-ref-05-m0-b`: exit 0, 0.58 s
- `repeat-ref-05-m1-a`: exit 0, 0.83 s
- `repeat-ref-05-m1-b`: exit 0, 0.84 s
- `repeat-ref-05-m2-a`: exit 0, 0.84 s
- `repeat-ref-05-m2-b`: exit 0, 0.84 s
- `repeat-ref-05-m3-a`: exit 0, 0.88 s
- `repeat-ref-05-m3-b`: exit 0, 0.88 s
- `repeat-raft-column-m0-a`: exit 0, 0.65 s
- `repeat-raft-column-m0-b`: exit 0, 0.58 s
- `repeat-raft-column-m1-a`: exit 0, 0.39 s
- `repeat-raft-column-m1-b`: exit 0, 0.48 s
- `repeat-raft-column-m2-a`: exit 0, 0.52 s
- `repeat-raft-column-m2-b`: exit 0, 0.47 s
- `repeat-raft-column-m3-a`: exit 0, 0.83 s
- `repeat-raft-column-m3-b`: exit 0, 0.88 s

| model | mode | two runs identical | first differing file | time 1, s | time 2, s | same as default |
| --- | --- | --- | --- | --- | --- | --- |
| ref-02 | default | yes | - | 0.604 | 0.651 | - |
| ref-02 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.859 | 0.846 | yes |
| ref-02 | same + set num_threads 1 | yes | - | 0.846 | 0.849 | yes |
| ref-02 | same + taskset -c 0 | yes | - | 0.871 | 0.884 | yes |
| ref-05 | default | yes | - | 0.724 | 0.584 | - |
| ref-05 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.835 | 0.838 | yes |
| ref-05 | same + set num_threads 1 | yes | - | 0.845 | 0.837 | yes |
| ref-05 | same + taskset -c 0 | yes | - | 0.883 | 0.882 | yes |
| raft-column | default | yes | - | 0.649 | 0.584 | - |
| raft-column | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.393 | 0.481 | yes |
| raft-column | same + set num_threads 1 | yes | - | 0.517 | 0.473 | yes |
| raft-column | same + taskset -c 0 | yes | - | 0.826 | 0.880 | yes |

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-02: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |
| ref-05: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |

## Acceptance checks

All 76 acceptance checks pass.

# suanPan `bf64343`: `/root/.cache/sikkatu/suanpan/suanPan-bf64343-linux-arm64/suanPan`

## 2. ref-01 and ref-02 against hand formulas (plus ref-05)

- `ref-01`: exit 0, 0.43 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-log`: exit 0, 0.40 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-01-np`: exit 0, 0.41 s
- `ref-02-log`: exit 0, 0.42 s
- `ref-02-np`: exit 0, 0.47 s
- `ref-02`: exit 0, 0.44 s
- `ref-02-n4`: exit 0, 0.42 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-02-cons`: exit 0, 0.47 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `ref-05`: exit 0, 0.44 s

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

- `sign-+Fx`: exit 0, 0.42 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fx`: exit 0, 0.39 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Fy`: exit 0, 0.41 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fy`: exit 0, 0.42 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Fz`: exit 0, 0.41 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Fz`: exit 0, 0.41 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Mx`: exit 0, 0.40 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Mx`: exit 0, 0.40 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+My`: exit 0, 0.39 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--My`: exit 0, 0.41 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign-+Mz`: exit 0, 0.41 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `sign--Mz`: exit 0, 0.41 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| load at the tip | S at x = 0: S[0], S[1], S[2] | RF of node 1 (U1..UR3) | U of node 5 (U1..UR3) |
| --- | --- | --- | --- |
| +Fx | 10000.0, -4.63842e-11, -1.33475e-11 | -10000.0, 0, 2.15412e-30, 0, 1.33475e-11, 4.63842e-11 | 0.00666667, 3.10827e-18, 7.12077e-19, 0, -4.74718e-22, 2.07218e-21 |
| -Fx | -10000.0, 4.63842e-11, 1.33475e-11 | 10000.0, 0, -2.15412e-30, 0, -1.33475e-11, -4.63842e-11 | -0.00666667, -3.10827e-18, -7.12077e-19, 0, 4.74718e-22, -2.07218e-21 |
| +Fy | -1.79625e-11, 3.00000e7, 3.52429e-10 | -1.22245e-11, -10000.0, 2.25797e-14, 0, 1.90466e-10, -3.00000e7 | 3.10827e-18, 2.66667, -1.90972e-17, 0, 9.54861e-21, 0.00133333 |
| -Fy | 1.79625e-11, -3.00000e7, -3.52429e-10 | 1.22245e-11, 10000.0, -2.25797e-14, 0, -1.90466e-10, 3.00000e7 | -3.10827e-18, -2.66667, 1.90972e-17, 0, -9.54861e-21, -0.00133333 |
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

Axes: cantilevers of section B along X, Y and Z, 10 kN at the tip; the tip displacement against L/(E*A) or L^3/(3*E*I_y), I_y = 3.125e9:

- `axes-pXv001Fz`: exit 0, 0.44 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pYv001Fz`: exit 0, 0.44 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv100Fx`: exit 0, 0.43 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv100Fz`: exit 0, 0.40 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv010Fy`: exit 0, 0.46 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `axes-pZv010Fz`: exit 0, 0.44 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| axes +X, v = 0 0 1, Fz: tip displacement, mm (all six: 7.12077e-19, -1.90972e-17, 0.960000, 0, -4.80000e-4, -9.54861e-21) | 0.960000 | 0.960000 | +0.000% | 0.500% | pass |
| axes +Y, v = 0 0 1, Fz: tip displacement, mm (all six: -1.90972e-17, -7.12077e-19, 0.960000, -4.80000e-4, 0, -9.54861e-21) | 0.960000 | 0.960000 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0, Fx: tip displacement, mm (all six: 0.960000, 1.90972e-17, 7.12077e-19, -9.54861e-21, 4.80000e-4, 0) | 0.960000 | 0.960000 | +0.000% | 0.500% | pass |
| axes +Z, v = 1 0 0, Fz: tip displacement, mm (all six: 7.12077e-19, -3.10827e-18, 0.00666667, 2.07218e-21, 4.74718e-22, 0) | 0.00666667 | 0.00666667 | +0.000% | 0.500% | pass |
| axes +Z, v = 0 1 0, Fy: tip displacement, mm (all six: 7.12077e-19, 0.00666667, 3.10827e-18, 2.07218e-21, 0, -4.74718e-22) | 0.00666667 | 0.960000 | -99.306% | 0.500% | differs (finding) |
| axes +Z, v = 0 1 0, Fz: tip displacement, mm (all six: -1.90972e-17, 3.10827e-18, 2.66667, 0.00133333, 0, 9.54861e-21) | 2.66667 | 0.00666667 | +39900.000% | 0.500% | differs (finding) |

## 4. Springs: Joint, Spring01, Spring02

- `springs-joint`: exit 0, 0.48 s
- `ref-06`: exit 0, 0.40 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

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

- `spring01-x`: exit 0, 0.43 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring01-y`: exit 0, 0.39 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. / [ERROR] Newton.cpp:101 ~> Error code 1 received.`
- `spring01-z`: exit 0, 0.41 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring02-x`: exit 0, 0.45 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`
- `spring02-y`: exit 0, 0.45 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. / [ERROR] Newton.cpp:101 ~> Error code 1 received.`
- `spring02-z`: exit 0, 0.41 s; log: `[WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead.`

| element | load along | exit | U of node 2 | log |
| --- | --- | --- | --- | --- |
| Spring01 | X | 0 | 1.00000, 0 | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring01 | Y | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. |
| Spring01 | Z | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring02 | X | 0 | 1000000, 0 | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |
| Spring02 | Y | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. / [ERROR] BandMat.hpp:153 ~> Error code 1 received, the matrix is probably singular. |
| Spring02 | Z | 0 | all zero: the load did not reach the node | [WARNING] BandMat.hpp:62 ~> The storage requirement for the banded matrix is larger than that of a full matrix, consider using a full/sparse matrix instead. |

## 5. Rigid link of a separate pile cap (ref-09) and a B31 column on an S4 raft

- `ref-09`: exit 0, 0.46 s
- `raft-column`: exit 0, 0.48 s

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
| ref-09 pile 11: \|u - (u_node + theta x r)\|, mm | 2.87345e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 12: \|u - (u_node + theta x r)\|, mm | 3.39478e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 13: \|u - (u_node + theta x r)\|, mm | 1.55573e-9 | 0 | +0.000% | 0.000% | pass |
| ref-09 pile 14: \|u - (u_node + theta x r)\|, mm | 8.82801e-10 | 0 | +0.000% | 0.000% | pass |
| raft: spring force on the more loaded side, N (x = +1500) | 141667 | 141667 | -0.000% | 0.500% | pass |
| raft: spring force on the other side, N | 108333 | 108333 | -0.000% | 0.500% | pass |
| raft: sum of the four spring forces, N | 500000 | 500000 | -0.000% | 0.500% | pass |

## 6-7. ModalRecorder, ModalForceRecorder and HDF5 (ref-11, ref-12)

Readers: hdf5-pure 0.48.0.

- `ref-11`: exit 0, 0.39 s
  - ref-11 mode 1: 4 element datasets in `Mode 1/Elements`, sizes [12, 12, 12, 12]; 5 node datasets
  - ref-11 mode 2: 4 element datasets in `Mode 2/Elements`, sizes [12, 12, 12, 12]; 5 node datasets
  - ref-11 mode 3: 4 element datasets in `Mode 3/Elements`, sizes [12, 12, 12, 12]; 5 node datasets
- `ref-12`: exit signal, 0.62 s
  - `ref-12`: no `R1-Modal.h5`
  - `ref-12`: no `R2-ModalForce.h5`
  - `ref-12`: no `Eigenvalue.h5`
- `ref-12-truss`: exit 0, 0.61 s
- `ref-12-single`: exit 0, 0.69 s

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-11 f1 from R1-Modal.h5, Hz | 6.89161 | 6.89161 | +0.000% | 1.000% | pass |
| ref-11 f2 from R1-Modal.h5, Hz | 11.4860 | 11.4860 | +0.000% | 1.000% | pass |
| ref-11 f3 from R1-Modal.h5, Hz | 137.832 | 137.832 | -0.000% | 1.000% | pass |
| ref-11: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference | 0 | 0 | +0.000% | 0.000% | pass |
| ref-11: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference (the log prints 5 significant digits) | 3.20009e-6 | 0 | +0.000% | 0.003% | pass |
| ref-11 effective mass share of mode 1 along U1 | 1.00000 | 1.00000 | +0.000% | 1.000% | pass |
| ref-11 effective mass share of mode 2 along U2 | 1.00000 | 1.00000 | +0.000% | 1.000% | pass |
| ref-11 effective mass share of mode 3 along U3 | 1.00000 | 1.00000 | +0.000% | 1.000% | pass |
| ref-11: modes in R2-ModalForce.h5 | 3.00000 | 3.00000 | +0.000% | 0.000% | pass |
| ref-11 mode 1: \|K*phi - omega^2*m*phi\| at node 5, relative | 5.37197e-11 | 0 | +0.000% | 0.000% | pass |
| ref-11 mode 2: \|K*phi - omega^2*m*phi\| at node 5, relative | 1.22749e-10 | 0 | +0.000% | 0.000% | pass |
| ref-11 mode 3: \|K*phi - omega^2*m*phi\| at node 5, relative | 6.56749e-10 | 0 | +0.000% | 0.000% | pass |
| ref-12 f1 from log, Hz | none | 5.24604 | - | 1.000% | differs (finding) |
| ref-12 f2 from log, Hz | none | 13.7343 | - | 1.000% | differs (finding) |
| ref-12-truss f1 from R1-Modal.h5, Hz | 5.24604 | 5.24604 | -0.000% | 1.000% | pass |
| ref-12-truss f2 from R1-Modal.h5, Hz | 13.7343 | 13.7343 | -0.000% | 1.000% | pass |
| ref-12-truss: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference | 0 | 0 | +0.000% | 0.000% | pass |
| ref-12-truss: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference (the log prints 5 significant digits) | 8.69979e-6 | 0 | +0.001% | 0.003% | pass |
| ref-12-truss \|participation factor\| of mode 1, t^0.5 | 6.15537 | 6.15537 | +0.000% | 1.000% | pass |
| ref-12-truss effective mass of mode 1, t | 37.8885 | 37.8885 | +0.000% | 1.000% | pass |
| ref-12-truss \|participation factor\| of mode 2, t^0.5 | 1.45309 | 1.45309 | -0.000% | 1.000% | pass |
| ref-12-truss effective mass of mode 2, t | 2.11146 | 2.11146 | -0.000% | 1.000% | pass |
| ref-12-single f1 from R1-Modal.h5, Hz | 5.24604 | 5.24604 | -0.000% | 1.000% | pass |
| ref-12-single f2 from R1-Modal.h5, Hz | 13.7343 | 13.7343 | -0.000% | 1.000% | pass |
| ref-12-single: Frequency of R1-Modal.h5 against Eigenvalue.h5, max relative difference | 0 | 0 | +0.000% | 0.000% | pass |
| ref-12-single: Frequency of R1-Modal.h5 against the log (`peek eigenvalue`), max relative difference (the log prints 5 significant digits) | 8.69842e-6 | 0 | +0.001% | 0.003% | pass |
| ref-12-single \|participation factor\| of mode 1, t^0.5 | 6.15537 | 6.15537 | +0.000% | 1.000% | pass |
| ref-12-single effective mass of mode 1, t | 37.8885 | 37.8885 | +0.000% | 1.000% | pass |
| ref-12-single \|participation factor\| of mode 2, t^0.5 | 1.45309 | 1.45309 | -0.000% | 1.000% | pass |
| ref-12-single effective mass of mode 2, t | 2.11146 | 2.11146 | -0.000% | 1.000% | pass |

## 8. Repeatability: the same model twice, recorder files compared byte by byte

- `repeat-ref-02-m0-a`: exit 0, 0.70 s
- `repeat-ref-02-m0-b`: exit 0, 0.58 s
- `repeat-ref-02-m1-a`: exit 0, 0.84 s
- `repeat-ref-02-m1-b`: exit 0, 0.88 s
- `repeat-ref-02-m2-a`: exit 0, 0.86 s
- `repeat-ref-02-m2-b`: exit 0, 0.84 s
- `repeat-ref-02-m3-a`: exit 0, 0.84 s
- `repeat-ref-02-m3-b`: exit 0, 0.82 s
- `repeat-ref-05-m0-a`: exit 0, 0.76 s
- `repeat-ref-05-m0-b`: exit 0, 0.60 s
- `repeat-ref-05-m1-a`: exit 0, 0.83 s
- `repeat-ref-05-m1-b`: exit 0, 0.84 s
- `repeat-ref-05-m2-a`: exit 0, 0.83 s
- `repeat-ref-05-m2-b`: exit 0, 0.85 s
- `repeat-ref-05-m3-a`: exit 0, 0.84 s
- `repeat-ref-05-m3-b`: exit 0, 0.82 s
- `repeat-raft-column-m0-a`: exit 0, 0.67 s
- `repeat-raft-column-m0-b`: exit 0, 0.58 s
- `repeat-raft-column-m1-a`: exit 0, 0.82 s
- `repeat-raft-column-m1-b`: exit 0, 0.85 s
- `repeat-raft-column-m2-a`: exit 0, 0.84 s
- `repeat-raft-column-m2-b`: exit 0, 0.84 s
- `repeat-raft-column-m3-a`: exit 0, 0.87 s
- `repeat-raft-column-m3-b`: exit 0, 0.86 s

| model | mode | two runs identical | first differing file | time 1, s | time 2, s | same as default |
| --- | --- | --- | --- | --- | --- | --- |
| ref-02 | default | yes | - | 0.698 | 0.580 | - |
| ref-02 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.838 | 0.878 | yes |
| ref-02 | same + set num_threads 1 | yes | - | 0.855 | 0.843 | yes |
| ref-02 | same + taskset -c 0 | yes | - | 0.842 | 0.822 | yes |
| ref-05 | default | yes | - | 0.758 | 0.601 | - |
| ref-05 | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.831 | 0.840 | yes |
| ref-05 | same + set num_threads 1 | yes | - | 0.828 | 0.846 | yes |
| ref-05 | same + taskset -c 0 | yes | - | 0.839 | 0.822 | yes |
| raft-column | default | yes | - | 0.667 | 0.585 | - |
| raft-column | OMP/OPENBLAS/MKL_NUM_THREADS=1 | yes | - | 0.822 | 0.847 | yes |
| raft-column | same + set num_threads 1 | yes | - | 0.839 | 0.841 | yes |
| raft-column | same + taskset -c 0 | yes | - | 0.869 | 0.864 | yes |

| check | suanPan | hand | deviation | allowed | result |
| --- | --- | --- | --- | --- | --- |
| ref-02: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |
| ref-05: some mode gives identical files | 1.00000 | 1.00000 | +0.000% | 0.000% | pass |

## Acceptance checks

All 89 acceptance checks pass.

