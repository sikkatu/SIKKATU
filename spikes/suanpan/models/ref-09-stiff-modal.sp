# SPDX-License-Identifier: AGPL-3.0-or-later
# ref-09-stiff in a frequency step, where mpc crashes suanPan: the same cap, arms and springs,
# a point mass of 10.0 t on the node (translations only), no loads.
# Hand: two horizontal modes sqrt(4*k_h/m)/(2*pi) = 14.2353 Hz (along X and along Y) and a
# vertical one sqrt(4*k/m)/(2*pi) = 31.8310 Hz; the rotations carry no mass. The arms move these
# by about 1e-4 of them.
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
mass 60 1 10.0 1 2 3
fix 1 P 21 22 23 24
hdf5recorder 1 Modal U1 U2 U3
hdf5recorder 2 ModalForce
hdf5recorder 3 Eigen
step frequency 1 3
set band_mat 0
analyze ignore-warning
peek eigenvalue
save recorder 1 2 3
exit
