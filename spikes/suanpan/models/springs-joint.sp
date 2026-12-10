# SPDX-License-Identifier: AGPL-3.0-or-later
# Item 4: a three-direction spring. Joint with kx = 1000, ky = 2000, kz = 3000 N/mm between a
# free node and a pinned ground node at the same point; 1000 N along X on pair 1, along Y on
# pair 2, along Z on pair 3. Hand: 1.0, 0.5 and 0.3333 mm, the two other components zero.
# A Joint gives its nodes no DOF labels (U1, U2, U3); a zero mass (Mass3D, DOFs 1 2 3) labels a
# node that nothing else touches, so fix, cload and mpc can find its DOFs.
material Elastic1D 11 1000
material Elastic1D 12 2000
material Elastic1D 13 3000
node 1 0 0 0
node 2 0 0 0
node 3 1000 0 0
node 4 1000 0 0
node 5 2000 0 0
node 6 2000 0 0
element Joint 1 2 1 11 12 13
element Joint 2 4 3 11 12 13
element Joint 3 6 5 11 12 13
mass 11 1 0 1 2 3
mass 12 2 0 1 2 3
mass 13 3 0 1 2 3
mass 14 4 0 1 2 3
mass 15 5 0 1 2 3
mass 16 6 0 1 2 3
fix 1 P 1 3 5
cload 1 0 1000 U1 2
cload 2 0 1000 U2 4
cload 3 0 1000 U3 6
plainrecorder 1 Node U 2 4 6
plainrecorder 2 Element S 1 2 3
step static 1 1
set ini_step_size 1
set fixed_step_size true
set linear_system
converger RelIncreDisp 1 1E-10 10 0
analyze ignore-warning
save recorder 1 2
exit
