# SPDX-License-Identifier: AGPL-3.0-or-later
# ref-09: pile cap on four piles. A rigid node (node 1) and four springs at the corners of a
# 1500 mm square (+-750 mm): axial 100 kN/mm and horizontal 20 kN/mm each. On the node: N = 800 kN
# down, a moment of 200 kN*m that tilts the node towards the piles at y = +750 (about -X), and
# H = 80 kN along +X.
# Hand: settlement N/(4k) = 2.000 mm; rotation M/(k*sum y^2) = 8.889e-4 rad; pile reactions
# N/4 +- M*y/sum y^2 = 266.667 kN at y = +750 and 133.333 kN at y = -750; X displacement
# H/(4*k_h) = 1.000 mm, 20.0 kN per pile.
# Rigid link: mpc rows u_pile = u_node + theta_node x r for the three translations of every pile
# head (r from the node to the head; the heads carry springs only, so no rotations of their own).
# A 1000 mm B31 stub above the node gives it six degrees of freedom; its top is free.
# suanPan solves the stiffness alone before it applies the mpc multipliers, so the stiffness must
# not be singular: a very soft B31 (E = 0.01 MPa) hangs the node from a fixed node 3 below it; it
# changes the answers by about 4e-6 of them.
# A Joint gives its nodes no DOF labels (U1, U2, U3); a zero mass (Mass3D, DOFs 1 2 3) labels a
# node that nothing else touches, so fix, cload and mpc can find its DOFs.
material Elastic1D 1 30000
material Elastic1D 2 20000
material Elastic1D 3 100000
section Rectangle3D 2 400 400 1
orientation B3DL 2 1 0 0
node 1 0 0 0
node 2 0 0 1000
element B31 1 1 2 2 2
material Elastic1D 4 0.01
section Rectangle3D 3 400 400 4
node 3 0 0 -1000
element B31 2 3 1 3 2
fix 2 E 3
node 11 750 750 0
node 21 750 750 0
node 12 -750 750 0
node 22 -750 750 0
node 13 -750 -750 0
node 23 -750 -750 0
node 14 750 -750 0
node 24 750 -750 0
element Joint 31 11 21 2 2 3
element Joint 32 12 22 2 2 3
element Joint 33 13 23 2 2 3
element Joint 34 14 24 2 2 3
mass 41 11 0 1 2 3
mass 45 21 0 1 2 3
mass 42 12 0 1 2 3
mass 46 22 0 1 2 3
mass 43 13 0 1 2 3
mass 47 23 0 1 2 3
mass 44 14 0 1 2 3
mass 48 24 0 1 2 3
fix 1 P 21 22 23 24
mpc 101 0 0 11 U1 1 1 U1 -1 1 UR3 750
mpc 102 0 0 11 U2 1 1 U2 -1 1 UR3 -750
mpc 103 0 0 11 U3 1 1 U3 -1 1 UR1 -750 1 UR2 750
mpc 104 0 0 12 U1 1 1 U1 -1 1 UR3 750
mpc 105 0 0 12 U2 1 1 U2 -1 1 UR3 750
mpc 106 0 0 12 U3 1 1 U3 -1 1 UR1 -750 1 UR2 -750
mpc 107 0 0 13 U1 1 1 U1 -1 1 UR3 -750
mpc 108 0 0 13 U2 1 1 U2 -1 1 UR3 750
mpc 109 0 0 13 U3 1 1 U3 -1 1 UR1 750 1 UR2 -750
mpc 110 0 0 14 U1 1 1 U1 -1 1 UR3 -750
mpc 111 0 0 14 U2 1 1 U2 -1 1 UR3 -750
mpc 112 0 0 14 U3 1 1 U3 -1 1 UR1 750 1 UR2 750
cload 1 0 -800000 U3 1
cload 2 0 -200000000 UR1 1
cload 3 0 80000 U1 1
plainrecorder 1 Node U 1 11 12 13 14
plainrecorder 2 Element S 31 32 33 34
step static 1 1
set ini_step_size 1
set fixed_step_size true
set linear_system
converger RelIncreDisp 1 1E-10 10 0
set symm_mat false
analyze ignore-warning
save recorder 1 2
exit
