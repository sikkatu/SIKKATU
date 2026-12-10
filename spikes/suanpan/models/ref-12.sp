# SPDX-License-Identifier: AGPL-3.0-or-later
# ref-12: two-storey frame, shear model. Plane XZ; storeys 3000 mm; masses 20.0 t at both floor
# levels, columns massless. Rigid beams: the floor nodes are fixed against rotation and vertical
# displacement. Storey stiffness k = 24*E*I/h^3 = 56889 N/mm.
# Hand: omega^2 = (k/m)*(3 -+ sqrt 5)/2: f1 = 5.246 Hz (T1 = 0.1906 s), f2 = 13.734 Hz
# (T2 = 0.0728 s); shapes [1; 1.618] and [1; -0.618]; participation factors at phi^T*M*phi = 1:
# 6.155 and 1.453 t^0.5; effective masses 37.889 t (94.72%) and 2.111 t (5.28%); sum 40.000 t.
# Two K columns per storey (x = 0 and x = 6000); the floor nodes of each level are tied along X
# by one mpc row (U1 left - U1 right = 0); 10.0 t on each floor node. Whether a frequency step
# honours mpc is what this model shows: without the tie the two columns vibrate apart and the
# first two frequencies are both 5.246 Hz.
material Elastic1D 1 30000
section Rectangle3D 2 400 400 1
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
node 11 6000 0 0
node 12 6000 0 750
node 13 6000 0 1500
node 14 6000 0 2250
node 15 6000 0 3000
node 16 6000 0 3750
node 17 6000 0 4500
node 18 6000 0 5250
node 19 6000 0 6000
element B31 1 1 2 2 2
element B31 2 2 3 2 2
element B31 3 3 4 2 2
element B31 4 4 5 2 2
element B31 5 5 6 2 2
element B31 6 6 7 2 2
element B31 7 7 8 2 2
element B31 8 8 9 2 2
element B31 9 11 12 2 2
element B31 10 12 13 2 2
element B31 11 13 14 2 2
element B31 12 14 15 2 2
element B31 13 15 16 2 2
element B31 14 16 17 2 2
element B31 15 17 18 2 2
element B31 16 18 19 2 2
fix 1 E 1 11
fix 2 U3 5 9 15 19
fix 3 UR2 5 9 15 19
fix 4 U2 2 3 4 5 6 7 8 9 12 13 14 15 16 17 18 19
fix 5 UR1 2 3 4 5 6 7 8 9 12 13 14 15 16 17 18 19
fix 6 UR3 2 3 4 5 6 7 8 9 12 13 14 15 16 17 18 19
mpc 101 0 0 5 U1 1 15 U1 -1
mpc 102 0 0 9 U1 1 19 U1 -1
mass 21 5 10.0 1
mass 22 15 10.0 1
mass 23 9 10.0 1
mass 24 19 10.0 1
hdf5recorder 1 Modal U1
hdf5recorder 2 ModalForce
hdf5recorder 3 Eigen
step frequency 1 2
# full storage, as in suanPan's own frequency examples
set band_mat 0
set symm_mat false
analyze ignore-warning
peek eigenvalue
save recorder 1 2 3
exit
