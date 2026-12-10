# SPDX-License-Identifier: AGPL-3.0-or-later
# ref-06: column on springs. Column K, h = 3000 mm; the base sits on springs: axial 100 kN/mm,
# along X 20 kN/mm; base rotation fixed; N = 400 kN down and H = 40 kN along +X at the top.
# Hand: settlement of the top N/k + N*L/(E*A) = 4.000 + 0.250 = 4.250 mm;
# top displacement along X H/k_h + H*L^3/(3*E*I) = 2.000 + 5.625 = 7.625 mm.
# The spring is a Joint element: one Elastic1D material per degree of freedom, in global axes,
# between the base node 2 and the ground node 1 (same point, zero length).
# A Joint gives its nodes no DOF labels (U1, U2, U3); a zero mass (Mass3D, DOFs 1 2 3) labels a
# node that nothing else touches, so fix, cload and mpc can find its DOFs.
material Elastic1D 1 30000
material Elastic1D 2 20000
material Elastic1D 3 100000
section Rectangle3D 2 400 400 1
orientation B3DL 2 1 0 0
node 1 0 0 0
node 2 0 0 0
node 3 0 0 750
node 4 0 0 1500
node 5 0 0 2250
node 6 0 0 3000
element B31 1 2 3 2 2
element B31 2 3 4 2 2
element B31 3 4 5 2 2
element B31 4 5 6 2 2
# Joint tag node_i node_j material_U1 material_U2 material_U3
element Joint 5 2 1 2 2 3
mass 6 1 0 1 2 3
fix 1 P 1
fix 2 UR2 2
fix 3 U2 2 3 4 5 6
fix 4 UR1 2 3 4 5 6
fix 5 UR3 2 3 4 5 6
cload 1 0 -400000 U3 6
cload 2 0 40000 U1 6
plainrecorder 1 Node U 2 6
plainrecorder 2 Element S 5
step static 1 1
set ini_step_size 1
set fixed_step_size true
set linear_system
converger RelIncreDisp 1 1E-10 10 0
analyze ignore-warning
save recorder 1 2
exit
