# SPDX-License-Identifier: AGPL-3.0-or-later
# ref-01: cantilever. L = 3000 mm, section B (300 x 500, the 500 side in the bending plane),
# P = 10 kN down at the tip. Plane XZ (Z up); U2, UR1 and UR3 fixed everywhere.
# Hand: tip deflection P*L^3/(3*E*I) = 0.960 mm; moment at the support P*L = 30.0 kN*m;
# shear force and reaction 10.0 kN. Four B31 sub-elements of 750 mm.
material Elastic1D 1 30000
# Rectangle3D tag width height material: width along local z, height along local y
section Rectangle3D 1 500 300 1
# B3DL tag vx vy vz: the vector is the local z axis (here global Z)
orientation B3DL 1 0 0 1
node 1 0 0 0
node 2 750 0 0
node 3 1500 0 0
node 4 2250 0 0
node 5 3000 0 0
element B31 1 1 2 1 1
element B31 2 2 3 1 1
element B31 3 3 4 1 1
element B31 4 4 5 1 1
fix 1 E 1
fix 2 U2 2 3 4 5
fix 3 UR1 2 3 4 5
fix 4 UR3 2 3 4 5
cload 1 0 -10000 U3 5
plainrecorder 1 Node U 5
plainrecorder 2 Node RF 1
plainrecorder 3 Element S 1 2 3 4
step static 1 1
set ini_step_size 1
set fixed_step_size true
set linear_system
converger RelIncreDisp 1 1E-10 10 0
analyze ignore-warning
save recorder 1 2 3
exit
