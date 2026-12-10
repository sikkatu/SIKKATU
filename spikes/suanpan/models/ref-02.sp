# SPDX-License-Identifier: AGPL-3.0-or-later
# ref-02: beam on two supports. L = 6000 mm, section B, uniform q = 10 kN/m = 10 N/mm down;
# pin at the left end, roller at the right end. Plane XZ (Z up).
# Hand: mid-span deflection 5*q*L^4/(384*E*I) = 1.800 mm; mid-span moment q*L^2/8 = 45.0 kN*m;
# reactions 30.0 kN each. 16 B31 sub-elements of 375 mm.
# Load by lineudl3d: suanPan lumps q*le/2 of every segment to its two nodes (no moments).
# Lumped loads give the mid-span deflection low by 0.8/n^2 of it relative: 5% at n = 4,
# 0.31% at n = 16; the nodal moments stay exact.
material Elastic1D 1 30000
section Rectangle3D 1 500 300 1
orientation B3DL 1 0 0 1
node 1 0 0 0
node 2 375 0 0
node 3 750 0 0
node 4 1125 0 0
node 5 1500 0 0
node 6 1875 0 0
node 7 2250 0 0
node 8 2625 0 0
node 9 3000 0 0
node 10 3375 0 0
node 11 3750 0 0
node 12 4125 0 0
node 13 4500 0 0
node 14 4875 0 0
node 15 5250 0 0
node 16 5625 0 0
node 17 6000 0 0
element B31 1 1 2 1 1
element B31 2 2 3 1 1
element B31 3 3 4 1 1
element B31 4 4 5 1 1
element B31 5 5 6 1 1
element B31 6 6 7 1 1
element B31 7 7 8 1 1
element B31 8 8 9 1 1
element B31 9 9 10 1 1
element B31 10 10 11 1 1
element B31 11 11 12 1 1
element B31 12 12 13 1 1
element B31 13 13 14 1 1
element B31 14 14 15 1 1
element B31 15 15 16 1 1
element B31 16 16 17 1 1
fix 1 U1 1
fix 2 U3 1 17
fix 3 U2 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17
fix 4 UR1 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17
fix 5 UR3 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17
lineudl3d 1 0 -10 U3 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17
plainrecorder 1 Node U 9
plainrecorder 2 Node RF 1 17
plainrecorder 3 Element S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16
step static 1 1
set ini_step_size 1
set fixed_step_size true
set linear_system
converger RelIncreDisp 1 1E-10 10 0
analyze ignore-warning
save recorder 1 2 3
exit
