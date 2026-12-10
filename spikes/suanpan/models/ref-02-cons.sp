# SPDX-License-Identifier: AGPL-3.0-or-later
# ref-02: beam on two supports. L = 6000 mm, section B, uniform q = 10 kN/m = 10 N/mm down;
# pin at the left end, roller at the right end. Plane XZ (Z up).
# Hand: mid-span deflection 5*q*L^4/(384*E*I) = 1.800 mm; mid-span moment q*L^2/8 = 45.0 kN*m;
# reactions 30.0 kN each. 4 B31 sub-elements of 1500 mm.
# Load as consistent nodal loads: q*le at inner nodes, q*le/2 at the ends and the end moments
# +-q*le^2/12 about Y at the supports (the inner ones cancel). Exact nodal deflections for any n;
# the section moments recorded by B31 come from nodal displacements only.
material Elastic1D 1 30000
section Rectangle3D 1 500 300 1
orientation B3DL 1 0 0 1
node 1 0 0 0
node 2 1500 0 0
node 3 3000 0 0
node 4 4500 0 0
node 5 6000 0 0
element B31 1 1 2 1 1
element B31 2 2 3 1 1
element B31 3 3 4 1 1
element B31 4 4 5 1 1
fix 1 U1 1
fix 2 U3 1 5
fix 3 U2 1 2 3 4 5
fix 4 UR1 1 2 3 4 5
fix 5 UR3 1 2 3 4 5
cload 1 0 -15000 U3 2 3 4
cload 2 0 -7500 U3 1 5
cload 3 0 1.875e+06 UR2 1
cload 4 0 -1.875e+06 UR2 5
plainrecorder 1 Node U 3
plainrecorder 2 Node RF 1 5
plainrecorder 3 Element S 1 2 3 4
step static 1 1
set ini_step_size 1
set fixed_step_size true
set linear_system
converger RelIncreDisp 1 1E-10 10 0
analyze ignore-warning
save recorder 1 2 3
exit
