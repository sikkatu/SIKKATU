# SPDX-License-Identifier: AGPL-3.0-or-later
# ref-09 with stiff elements instead of mpc: the same pile cap, springs, loads and hand values
# as ref-09 (settlement 2.000 mm; rotation 8.889e-4 rad; pile reactions 266.667 and 133.333 kN;
# X displacement 1.000 mm, 20.0 kN per pile).
# Four B31 arms tie the node to the pile heads: 400 x 400, E = 3e8 MPa (1e4 times concrete). An
# arm is L = 1061 mm long; against the axial pile spring its flexibility is
# k*L^3/(3*E*I) = 6e-5, so the answers move by about that much. Without mpc the stiffness is not
# singular: no soft hanger, no stub above the node, no `set symm_mat false`.
# The arms lie in the XY plane; the orientation vector 0 0 -1 keeps the B3DL matrix symmetric
# for every horizontal direction except -X. The pile heads get their DOFs from the arms; the
# fixed ends of the Joints are touched by nothing else, so they keep their zero masses.
material Elastic1D 2 20000
material Elastic1D 3 100000
material Elastic1D 5 300000000
section Rectangle3D 4 400 400 5
orientation B3DL 3 0 0 -1
node 1 0 0 0
node 11 750 750 0
node 21 750 750 0
node 12 -750 750 0
node 22 -750 750 0
node 13 -750 -750 0
node 23 -750 -750 0
node 14 750 -750 0
node 24 750 -750 0
element B31 51 1 11 4 3
element B31 52 1 12 4 3
element B31 53 1 13 4 3
element B31 54 1 14 4 3
element Joint 31 11 21 2 2 3
element Joint 32 12 22 2 2 3
element Joint 33 13 23 2 2 3
element Joint 34 14 24 2 2 3
mass 45 21 0 1 2 3
mass 46 22 0 1 2 3
mass 47 23 0 1 2 3
mass 48 24 0 1 2 3
fix 1 P 21 22 23 24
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
analyze ignore-warning
save recorder 1 2
exit
