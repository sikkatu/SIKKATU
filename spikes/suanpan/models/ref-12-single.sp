# SPDX-License-Identifier: AGPL-3.0-or-later
# ref-12: two-storey frame, shear model. Plane XZ; storeys 3000 mm; masses 20.0 t at both floor
# levels, columns massless. Rigid beams: the floor nodes are fixed against rotation and vertical
# displacement. Storey stiffness k = 24*E*I/h^3 = 56889 N/mm.
# Hand: omega^2 = (k/m)*(3 -+ sqrt 5)/2: f1 = 5.246 Hz (T1 = 0.1906 s), f2 = 13.734 Hz
# (T2 = 0.0728 s); shapes [1; 1.618] and [1; -0.618]; participation factors at phi^T*M*phi = 1:
# 6.155 and 1.453 t^0.5; effective masses 37.889 t (94.72%) and 2.111 t (5.28%); sum 40.000 t.
# Fallback without a rigid link: one column 800 x 400 mm (800 along Y) with the same I.
# local z = global X here, so the width (local z) is the 400 mm side along X.
material Elastic1D 1 30000
section Rectangle3D 4 400 800 1
orientation B3DL 2 1 0 0
node 1 0 0 0
node 2 0 0 750
node 3 0 0 1500
node 4 0 0 2250
node 5 0 0 3000
node 6 0 0 3750
node 7 0 0 4500
node 8 0 0 5250
node 9 0 0 6000
element B31 1 1 2 4 2
element B31 2 2 3 4 2
element B31 3 3 4 4 2
element B31 4 4 5 4 2
element B31 5 5 6 4 2
element B31 6 6 7 4 2
element B31 7 7 8 4 2
element B31 8 8 9 4 2
fix 1 E 1
fix 2 U3 5 9
fix 3 UR2 5 9
fix 4 U2 2 3 4 5 6 7 8 9
fix 5 UR1 2 3 4 5 6 7 8 9
fix 6 UR3 2 3 4 5 6 7 8 9
mass 21 5 20.0 1
mass 22 9 20.0 1
hdf5recorder 1 Modal U1
hdf5recorder 2 ModalForce
hdf5recorder 3 Eigen
step frequency 1 2
# full storage, as in suanPan's own frequency examples
set band_mat 0
analyze ignore-warning
peek eigenvalue
save recorder 1 2 3
exit
